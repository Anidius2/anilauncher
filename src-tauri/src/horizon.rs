//! Horizon engine: a from-scratch Rust reimplementation of Minecraft: Java Edition
//! (its own engine, not JVM — Fabric/Forge mods and the AniLink companion do NOT apply).
//!
//! AniLauncher does not re-implement Horizon and never signs in for it. We treat it the
//! way we treat Bedrock: the player installs Horizon's own launcher, and we start it,
//! pointed at this build's folder. Account sign-in, game files and updates stay entirely
//! on Horizon's side. We deliberately never pass offline / no-account mode — running
//! Minecraft without proving ownership is Horizon's own offline setup, not something we
//! wire into the launcher.
//!
//! The one thing that can't be verified from here is Horizon's exact CLI. The two commands
//! below (`settings minecraft-dir <dir>` then `play`) come from Horizon's documented
//! launcher flow; if a future Horizon build renames them, only `run_launcher` needs a tweak.

use crate::instances;
use crate::state::AppState;
use crate::util::{now, Ctx, Res};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Minecraft version Horizon's open client currently targets.
pub const HORIZON_MC: &str = "26.3";

/// The Horizon launcher executable name on this OS.
fn exe_name() -> &'static str {
    if cfg!(windows) {
        "horizon-launcher.exe"
    } else {
        "horizon-launcher"
    }
}

/// Find the player's installed Horizon launcher: an explicit path in settings first,
/// then the usual install locations, then anything on PATH.
fn locate(state: &AppState) -> Option<PathBuf> {
    // 1. Explicit path set by the player in settings.
    if let Some(p) = state.settings().get("horizonPath").and_then(|v| v.as_str()) {
        let p = p.trim();
        if !p.is_empty() && Path::new(p).exists() {
            return Some(PathBuf::from(p));
        }
    }
    // 2. Common install locations.
    let mut roots: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        for var in ["LOCALAPPDATA", "PROGRAMFILES", "PROGRAMFILES(X86)", "APPDATA"] {
            if let Ok(base) = std::env::var(var) {
                roots.push(PathBuf::from(&base).join("Horizon"));
                roots.push(PathBuf::from(&base).join("Programs").join("Horizon"));
                roots.push(PathBuf::from(&base).join("horizon"));
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            roots.push(PathBuf::from(&home).join(".local/share/Horizon"));
            roots.push(PathBuf::from(&home).join("Applications/Horizon"));
        }
        roots.push(PathBuf::from("/opt/Horizon"));
        roots.push(PathBuf::from("/usr/local/bin"));
    }
    for root in roots {
        let cand = root.join(exe_name());
        if cand.exists() {
            return Some(cand);
        }
    }
    // 3. On PATH.
    let which = if cfg!(windows) { "where" } else { "which" };
    let mut cmd = Command::new(which);
    cmd.arg(exe_name());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            if let Some(line) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let p = PathBuf::from(line.trim());
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    None
}

const NOT_FOUND: &str = "Не найден лаунчер Horizon. Скачай его с playhorizon.dev, установи, \
    и, если AniLauncher его не видит, укажи путь к horizon-launcher в настройках (поле «horizonPath»). \
    Вход в аккаунт и файлы игры Horizon держит у себя — AniLauncher только запускает его.";

#[cfg(windows)]
fn no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(CREATE_NO_WINDOW);
}
#[cfg(not(windows))]
fn no_window(_cmd: &mut Command) {}

/// Point Horizon at this build's folder, then start it. Never sets offline mode.
fn run_launcher(launcher: &Path, data_dir: &Path) -> Res<std::process::Child> {
    // Best effort: tell Horizon which folder to use for this build. If the command
    // shape differs on the installed version it just no-ops; we still start the game.
    let mut setup = Command::new(launcher);
    setup
        .args(["settings", "minecraft-dir"])
        .arg(data_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    no_window(&mut setup);
    let _ = setup.status();

    // Start Horizon's own launcher (its window handles sign-in and Play). No offline flag.
    let mut play = Command::new(launcher);
    play.arg("play")
        .current_dir(data_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // GUI launcher: leave its window visible (do not hide it).
    play.spawn().ctx("Не удалось запустить лаунчер Horizon")
}

/// Launch a Horizon build. Mirrors the Java path's running-state / console plumbing so the
/// launcher UI (running indicator, Stop, console) behaves the same.
pub async fn launch<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>, id: String) -> Res<()> {
    if state.running.lock().map(|r| r.contains_key(&id)).unwrap_or(false) {
        return Err("Эта сборка уже запущена".into());
    }
    let mut inst = instances::load(&state, &id)?;
    let launcher = locate(&state).ok_or_else(|| NOT_FOUND.to_string())?;
    let data_dir = instances::game_dir(&state, &id);
    std::fs::create_dir_all(&data_dir).ctx("Не удалось создать папку сборки")?;

    let logs = instances::dir(&state, &id).join("logs");
    std::fs::create_dir_all(&logs).ctx("Не удалось создать папку логов")?;
    let log_path = logs.join("latest-launch.log");
    let mut log = std::fs::File::create(&log_path).ctx("Не удалось создать лог")?;

    let mut child = run_launcher(&launcher, &data_dir)?;
    let pid = child.id();
    if let Ok(mut r) = state.running.lock() {
        r.insert(id.clone(), pid);
    }
    inst.last_played = Some(now());
    let _ = instances::store(&state, &inst);
    let _ = app.emit("game-started", json!({"instanceId": id, "mc": HORIZON_MC}));

    // Pipe the launcher's output into the build log + live console.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    for pipe in [
        child.stdout.take().map(|o| Box::new(o) as Box<dyn std::io::Read + Send>),
        child.stderr.take().map(|e| Box::new(e) as Box<dyn std::io::Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let tx = tx.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let reader = std::io::BufReader::new(pipe);
            for line in reader.split(b'\n').map_while(Result::ok) {
                let text = String::from_utf8_lossy(&line).trim_end_matches('\r').to_string();
                if tx.send(text).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);
    let app_log = app.clone();
    let id_log = id.clone();
    let pump = std::thread::spawn(move || {
        use std::io::Write;
        let mut batch: Vec<String> = Vec::new();
        let mut last = std::time::Instant::now();
        loop {
            match rx.recv_timeout(std::time::Duration::from_millis(150)) {
                Ok(line) => {
                    let _ = writeln!(log, "{line}");
                    batch.push(line);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if !batch.is_empty() && (batch.len() >= 200 || last.elapsed().as_millis() >= 150) {
                let _ = app_log.emit("game-log", json!({"instanceId": id_log, "lines": std::mem::take(&mut batch)}));
                last = std::time::Instant::now();
            }
        }
        if !batch.is_empty() {
            let _ = app_log.emit("game-log", json!({"instanceId": id_log, "lines": batch}));
        }
        let _ = log.flush();
    });

    let app2 = app.clone();
    let started = now();
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code());
        let _ = pump.join();
        let st = app2.state::<AppState>();
        if let Ok(mut r) = st.running.lock() {
            r.remove(&id);
        }
        if let Ok(mut i) = instances::load(&st, &id) {
            i.play_seconds += now().saturating_sub(started);
            let _ = instances::store(&st, &i);
        }
        crate::stats::record(&st, &id, started, now());
        if let Some(w) = app2.get_webview_window("main") {
            if !w.is_visible().unwrap_or(true) {
                let _ = w.show();
                let _ = w.set_focus();
            }
        }
        let _ = app2.emit(
            "game-exited",
            json!({"instanceId": id, "code": code, "hints": [], "crashReport": null, "linkDisabled": false}),
        );
    });
    Ok(())
}
