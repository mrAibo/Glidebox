# Интерфейсы и правила проекта

## Правила проекта (из `AGENTS.md`, обязательны для всех тасков)

- Поведенческие тесты — только E2E. Нельзя добавлять юнит-тесты, Vitest, Testing Library, inline `#[cfg(test)] mod tests` в Rust, Android JVM-тесты. Нативные сценарии — в `app/src-tauri/tests/native_e2e.rs` (feature `native-e2e`), команды фикстур — в `app/src-tauri/src/native_e2e.rs`.
- E2E-регрессия пишется **до** исправления поведения и должна падать на старом коде.
- Граница Telegram — контролируемые фикстуры; в тесте и в отчёте честно сказать, что это фикстура.
- Сохранять изоляцию аккаунтов, целостность и восстановление зашифрованных данных, поведение передач, защиту релиза.
- Android-проект и исходники Android не коммитить и не публиковать. Общие файлы (`upload.rs` с `cfg(mobile)`) править можно; ничего не пушить.
- Перед сдачей таска, меняющего тесты: `node scripts/check-test-policy.cjs`.

## Команды

| Что | Команда (из корня репозитория) |
|---|---|
| Нативный E2E (весь) | `cargo test --locked --manifest-path app/src-tauri/Cargo.toml --features native-e2e --test native_e2e` |
| Нативный E2E (один) | то же `-- <имя_теста> --exact` |
| Форматирование | `cargo fmt --manifest-path app/src-tauri/Cargo.toml --all -- --check` |
| Clippy | `cargo clippy --locked --manifest-path app/src-tauri/Cargo.toml --features native-e2e --lib --all-targets -- -D warnings` |
| Политика тестов | `node scripts/check-test-policy.cjs` |
| Локализации (если трогались `app/src/locales`) | `npm run i18n:check --prefix app` (нужен `npm ci --prefix app`) |
| Типы фронта (если трогался `app/src`) | `npm run build:verify --prefix app` |

Полная проверка: `cargo test --locked --manifest-path app/src-tauri/Cargo.toml --features native-e2e --test native_e2e`

Стек: Tauri 2, Rust (edition проекта, `Cargo.lock` — `--locked`), React/TypeScript в `app/`, grammers git rev `d07f96f`. Новые E2E этой сборки называются с префиксом `audit_` — его запускает целевая проверка каждого таска.

## Границы, решённые в спецификации

### Политика лимитов (A08, I02) — `app/src-tauri/src/crypto/policy.rs`
- Владеет: `pub const TELEGRAM_FREE_MAX_FILE_SIZE: u64 = 2_000_000_000;`, `pub const TELEGRAM_PREMIUM_MAX_FILE_SIZE: u64 = 4_000_000_000;`, `pub fn telegram_max_file_size(premium: bool) -> u64`.
- `MAX_CIPHERTEXT_SIZE` = `TELEGRAM_PREMIUM_MAX_FILE_SIZE` (предел чтения).
- `TELEGRAM_MAX_FILE_SIZE`, `TELEGRAM_MAX_FILE_BYTES` (executor), `MAX_ZIP_SOURCE_BYTES` (folder_tools) и литералы в `remote_upload.rs`/`api_routes.rs` удаляются; вызовы получают лимит из функции.
- Текст ошибки лимита: `File exceeds the Telegram limit of {limit} bytes (2 GB; 4 GB with Telegram Premium)` — подстрока `2 GB` сохраняется для распознавания во фронте.

### Флаг Premium (I02) — `app/src-tauri/src/workspace/account.rs`
- Экспонирует: `pub(crate) fn account_is_premium(...) -> bool` (кэш на аккаунт, заполняется из `get_me()`: `match &user.raw { tl::enums::User::User(u) => u.premium, _ => false }`). Неизвестно → `false` (консервативно).
- Фикстура E2E задаёт флаг для синтетического аккаунта.

### Хелпер transfer_id (A05) — `app/src-tauri/src/commands/fs/transfer_support.rs`
- `pub(crate) fn validate_transfer_id(id: &str) -> Result<(), String>`: 1–128 символов `[A-Za-z0-9_-]`, иначе `Err("Invalid transfer id")`.
- Вызывается на входе каждой команды, принимающей `transfer_id` (`String` или `Option<String>`).

### Сироты синхронизации (A01) — `app/src-tauri/src/sync_engine/` + `db.rs`
- Таблица `sync_orphans(pair_id INTEGER, message_id INTEGER, relative_path TEXT, created_at INTEGER, last_error TEXT, PRIMARY KEY(pair_id, message_id))` через миграцию в стиле `db_migrations`.
- При откате: удаление ок → ничего; ошибка → запись в `sync_orphans` + строка `sync_log`.
- Перед построением удалённого дерева прохода: повтор удаления сирот пары; «сообщения нет» = успех; message_id из `sync_orphans` не участвуют в `insert_remote_file`.

### Публикация (A02) — `app/src-tauri/src/upload_publication.rs`, `commands/fs/upload.rs`
- `with_upload_id` и стабильный id доступны и мобильной сборке; один `NonZeroI64` на логическую загрузку генерируется до цикла повторов.

### Скачивание (A04) — `app/src-tauri/src/commands/fs/download.rs`
- Ошибка чанка: `flood_wait_seconds(&err)` → ждать `min(n, 300)` с, прерываемо отменой; иначе `backoff_ms(attempt, …)` с растущим `attempt`.

### Импорт по URL (A06) — `app/src-tauri/src/commands/fs/remote_upload.rs`
- С активным прокси соединение через прокси идёт к проверенному IP-литералу; SNI/Host — исходное имя. Нет локального DNS → `Err` с упоминанием DNS и прокси.

### Хеш содержимого (I04) — `db.rs` + upload/download
- Таблица `file_content_hashes(account_owner INTEGER, folder_key TEXT, message_id INTEGER, sha256 TEXT, size INTEGER, PRIMARY KEY(account_owner, folder_key, message_id))` (или столбец в `file_inventory`, если исполнитель найдёт это проще и миграция чище — записать решение в отчёт таска).
- Загрузка (не зашифрованная): хеш потоком во время чтения файла, запись после публикации.
- Скачивание: если хеш известен — сверка `.tdpart` до `publish_download_file`; несовпадение → `Err("Integrity check failed: …")`, `.tdpart` удалён.
- Команда `cmd_verify_file_integrity(...) -> { status: "match" | "mismatch" | "unknown" }`, зарегистрирована в `lib.rs`; фронт: пункт контекстного меню файла, строки во всех локалях.

## Что построили сданные таски

(заполняется по мере сдачи)
