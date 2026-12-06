# Архитектура Telegram Drive

Указатели для работы без разведки. Файлы в `.autopilot/` здесь не описаны. Правила тестов — в `AGENTS.md` и `TESTING.md`, здесь не дублируются.

Путь `docs/` и `Docs/` на Windows (NTFS, регистр не важен) — одна папка. Git хранит её как `Docs/`.

## Что за система

- Telegram как хранилище файлов: файлы лежат в сообщениях Telegram, метаданные и очереди — в локальном SQLite.
- Desktop: Tauri 2. Фронтенд React/TypeScript в `app/src/`, бэкенд Rust в `app/src-tauri/src/`.
- Android: та же Rust-библиотека через Tauri mobile. Android-проект локальный, в git не публикуется (`app/src-tauri/gen/` в `.gitignore`).
- Версия пакета: `app/src-tauri/Cargo.toml` (`version`). Схема SQLite: `APPLICATION_SCHEMA_VERSION` в `app/src-tauri/src/db_migrations.rs`.

## Поток данных

1. UI: `app/src/main.tsx` → `app/src/App.tsx`. Состояние в `app/src/context/` (Settings, Sync, Upload choice, Update, Theme, Confirm). Логика в `app/src/hooks/` (`useFileUpload.ts`, `useFileDownload.ts`, `useWorkspace.ts`, `useSyncEngine.ts`).
2. Вызов бэкенда: `invoke` из `@tauri-apps/api/core`. Вызовы идут и из `app/src/services/` (например `workspace.ts`, `desktopTransferEngine.ts`), и прямо из компонентов (50 файлов импортируют `invoke`, например `components/desktop/dashboard/MediaPlayer.tsx`). Единого шлюза нет: чтобы найти команду, ищите имя `cmd_*` через grep по `app/src`.
3. Регистрация команд: `app/src-tauri/src/lib.rs`, функция `run()` (около строки 945), `tauri::generate_handler!` (около строки 1366). Вход приложения: `app/src-tauri/src/main.rs` → `app_lib::run()`.
4. Команды (`app/src-tauri/src/commands/`): тонкий слой. Проверка входа, затем вызов доменного модуля. Файловые операции — `commands/fs/` (`upload.rs`, `download.rs`, `download_source.rs`, `remote_upload.rs`, `listing.rs`, `folders.rs`, `file_ops.rs`, `integrity.rs`, `transfer_support.rs`).
5. Долгие операции: `transfer_engine.rs` — durable очередь передач, владеет бэкенд (SQLite, `journal_mode=WAL`). Загрузка публикуется через `upload_publication.rs` и `upload_service.rs`. Видео-подготовка — `desktop_video_upload.rs`.
6. Синхронизация папок: `app/src-tauri/src/sync_engine/` (`planner.rs`, `executor.rs`, `orphans.rs`, `watcher.rs`, `readiness.rs`).
7. Аккаунт и кэш: `app/src-tauri/src/workspace/` (`account.rs` — `AccountGuard`; `store.rs`; `cache_core.rs`; `packs.rs`; `playback.rs`; `remote_changes.rs`). Инвентарь папок: `file_inventory.rs`. Полнотекстовый поиск: `local_search.rs` (только в памяти).
8. Шифрование: `app/src-tauri/src/crypto/` (`envelope/` — формат файла, `vault/` — хранилище ключей, `kdf.rs` — Argon2 через crate `argon2`, `policy.rs` — лимиты). Команды шифрования: `crypto_commands.rs`.
9. Локальные HTTP-серверы (Actix): REST `api_routes.rs` (контракт `app/src-tauri/api/openapi-v1.json`), WebDAV `webdav.rs`, страницы общих ссылок `share_routes.rs`, медиа/HLS `fmp4_remux.rs` и `server.rs`. CORS — `local_cors.rs`.
10. Telegram: клиент grammers (см. Cargo.toml, зафиксированный rev).

## Границы модулей

- `commands/*` не содержит бизнес-логики длинных операций. Логика — в `transfer_engine`, `upload_publication`, `sync_engine`, `workspace`, `crypto`.
- SQLite: синхронные операции идут через `db.rs` на blocking pool (см. doc-комментарий в начале блока). Схема меняется только через `db_migrations.rs`.
- Фронтенд не знает о Telegram напрямую: только команды `cmd_*` и события Tauri.
- Desktop и mobile разведены: `app/src/components/desktop/` и `app/src/components/mobile/`, в Rust — `cfg(desktop)` и `cfg(mobile)`. Общие файлы (например `commands/fs/upload.rs`) правятся с обеих сторон.
- Фикстуры для тестов компилируются только с фичей `native-e2e` (`app/src-tauri/Cargo.toml`): `app/src-tauri/src/native_e2e.rs`, `commands/fs/fixture_telegram.rs`, `sync_engine/native_fixture.rs`, `test-support/`. В обычной сборке их нет.

## Соглашения (устоявшиеся)

- Лимит размера файла: один источник — `crypto/policy.rs`. Брать `telegram_max_file_size(is_premium)`, а не литералы. Флаг Premium: `AccountGuard::is_premium()` и `note_user()` в `workspace/account.rs`. Только в памяти; до `get_me` — `false`. Текст ошибки содержит `2 GB` (фронтенд распознаёт эту подстроку).
- `transfer_id`: валидация (`validate_transfer_id`, `validate_optional_transfer_id` в `commands/fs/transfer_support.rs`) на входе каждой команды, которая его принимает. Ошибка: `Invalid transfer id`.
- Стабильный id логической загрузки: один `NonZeroI64` на загрузку, создаётся до цикла повторов (`upload_publication.rs`: `new_upload_id`, `scoped`). Доступен и в mobile-сборке.
- Повтор при FLOOD_WAIT: `flood_wait_seconds` (`commands/utils.rs`, `pub(crate)`) в скачивании; пауза ограничена 300 с и прерывается отменой. Иначе — `backoff_ms` (`vpn_optimizer.rs`). Осторожно: есть и приватная `flood_wait_seconds` в `transfer_engine.rs` (возвращает `u32`), не путать.
- Сравнение токенов и секретов — `constant_time_eq` (grep по имени; используется в нескольких модулях).
- Целостность: таблица `file_content_hashes` (миграция `install_content_hashes`). Несовпадение — `Err("Integrity check failed: …")`, `.tdpart` удаляется.
- Сироты синхронизации: таблица `sync_orphans`, логика в `sync_engine/orphans.rs`.
- Прокси для импорта по URL: `resolve_public_remote_addrs` в `commands/fs/remote_upload.rs`. Соединение идёт к проверенному IP-литералу.
- Миграции: `install_*` и `validate_*` в `db_migrations.rs`, перед миграцией бэкап `pre-migration-v{N}`. Новая таблица = новая миграция, а не `CREATE TABLE` в коде.
- Локали: `app/src/i18n/locales/*.json` (24 файла). Пакуются `app/scripts/locale-catalog-packing.ts`, проверяются `app/scripts/i18n/validate-locales.cjs` и `scan-ui-literals.cjs`.
- Поиск (FTS5): `.cargo/config.toml` задаёт `SQLITE_ENABLE_FTS5`, `app/src-tauri/build/search-support.rs` проверяет это при сборке. Постоянные схемы поиска нет, поиск идёт в `:memory:`.

## Тесты (граница)

- Поведенческие тесты — E2E, см. `AGENTS.md`. Браузер: Playwright, `app/tests/e2e/` (`testDir` в `app/playwright.config.ts`), визуальные снимки — `app/tests/visual/__screenshots__/`.
- Нативные: `app/src-tauri/tests/native_e2e.rs` (+ `tests/native_e2e/upload_order.rs`), фичи `native-e2e`. Драйвер процесса: `app/src-tauri/test-support/native_e2e_driver.rs`.
- Telegram в тестах всегда фикстура. Личные сессии и реальный keychain в тестах не используются.
- Release-скрипты: `scripts/e2e/` (`assurance`, `packaged-startup`, `desktop-package`). Верхнеуровневый раннер: `scripts/run-e2e.cjs`.

## Где больно

- Telegram не доступен в тестах: всё, что касается реальной сети, загрузки и CDN, остаётся непроверенным и помечается так (см. `TESTING.md`).
- grammers зафиксирован на rev `d07f96f` и пропатчен локально: `app/src-tauri/vendor/grammers-mtsender/` (`PROVENANCE.md`). Обновление rev ломает патч, сначала читайте `PROVENANCE.md`.
- Android-файлы уже отслеживаются git (например `app/src-tauri/src/android_security.rs`, `app/src/services/androidReauthentication.ts`, `app/scripts/run-android-emulator-tests.sh`). Перед любым push запускайте `scripts/check-android-publication.cjs`. Список допущенных путей: `dependency-policy/android-publication-review.json`.
- `app/src-tauri/src/lib.rs` большой: регистрация команд и инициализация в одном файле. Новая команда = функция + строка в `generate_handler!`.
- Визуальные снимки сравниваются без перегенерации. Обновлять их без причины нельзя.
- Сборка Rust требует `.cargo/config.toml` (FTS5). Без него сборка падает на проверке `search-support.rs`.
- Полный нативный прогон на загруженной машине нестабилен (SQLite busy, таймаут готовности FFmpeg). Для таких прогонов `TESTING.md` рекомендует `RUST_TEST_THREADS=4`.

## Проверено

На 2026-12-06 зелёные: нативный E2E (275 passed), фильтр `audit_` (40 passed), `npm run build:verify --prefix app`, `cargo fmt --check`, `cargo clippy` с фичей и без неё (`-D warnings`), `node scripts/check-test-policy.cjs`, `node scripts/check-app-security.cjs`. Команды — в `TESTING.md`.

## Подробнее

- Продукт и пользователь: `README.md`, `CHANGELOG.md`.
- REST и WebDAV: `REST_API_Documentation.md`, `WEBDAV_GUIDE.md`. Папки с синхронизацией (Folder Sync): `SYNC_GUIDE.md`.
- Шифрование и восстановление: `Docs/TDENC2_FORMAT.md`, `Docs/ENCRYPTION_RECOVERY_DRILL.md`.
- Внешние файлы: `Docs/EXTERNAL_OPENING.md`. HEIC: `Docs/HEIC_PREVIEW.md`. Контракт паролей аутентификации: `Docs/AUTH_PASSWORD_CONTRACT.md`.
- Релиз и приёмка на устройствах: `Docs/RELEASE_ACCEPTANCE.md`. Локализация: `Docs/LOCALIZATION_REVIEW.md`.
