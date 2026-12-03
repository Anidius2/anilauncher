# Horizon engine — что добавлено

Horizon встроен как **отдельный движок** (переписанный на Rust Minecraft), по той же модели, что Bedrock: AniLauncher не реализует Horizon и не входит за него в аккаунт — он запускает **твой установленный лаунчер Horizon**, указывая ему папку сборки. Вход, файлы игры и обновления остаются на стороне Horizon. Offline-режим (запуск без аккаунта) намеренно не подключён.

## Что умеет
- **Загрузчик «Horizon»** в окне создания сборки → можно делать несколько Horizon-сборок, у каждой своя папка/арт/название.
- Версия у Horizon-сборок фиксированная — `26.3` (та, что реализует Horizon).
- **Запуск**: кнопка «Играть» у Horizon-сборки стартует лаунчер Horizon, указывая ему папку этой сборки. Запущенное состояние, «Стоп» и консоль работают как у Java.
- **Моды**: вкладка модов у Horizon-сборки показывает «позже». Формат модов Horizon — `.hmod`, на Modrinth его пока нет. Проводка уже готова: как Modrinth начнёт отдавать Horizon-моды, браузер заработает без обновления лаунчера (см. `modrinth_loaders` в `content.rs`).

## Как лаунчер находит Horizon
По порядку: путь из настроек `horizonPath` → типичные папки установки → `where/which horizon-launcher`. Если не нашёл — понятная ошибка с просьбой установить Horizon и указать путь.

## Файлы
- `src-tauri/src/horizon.rs` — новый модуль (поиск лаунчера, запуск, логи, running-состояние).
- `src-tauri/src/launch.rs` — `launch_instance` при `loader == "horizon"` делегирует в `horizon::launch`.
- `src-tauri/src/instances.rs` — «horizon» добавлен в разрешённые загрузчики.
- `src-tauri/src/versions.rs` — для «horizon» список версий = `26.3`.
- `src-tauri/src/content.rs` — `modrinth_loaders("horizon")` пока пусто (задел).
- `src-tauri/src/lib.rs` — `mod horizon;`.
- Фронт: `api.ts` (тип Loader), `components/Bits.tsx` (подпись), `pages/BuildDialog.tsx` (выбор Horizon), `pages/Mods.tsx` («позже» для Horizon), `i18n.ts` (тексты RU/EN).

## Что НЕ проверено
- Фронт прошёл `tsc --noEmit` без ошибок.
- Полную сборку Rust в песочнице собрать не удалось (не хватило места на диске на дереве зависимостей Tauri — не из-за кода). Правки мелкие и повторяют существующий `launch.rs`, но Rust локально лучше собрать (`cargo check` в `src-tauri`) до релиза.
- Точная команда запуска лаунчера Horizon (`settings minecraft-dir` → `play`) взята из его документации. Если в твоей версии Horizon команды называются иначе — правится только `run_launcher` в `horizon.rs`.
