# Предложение для AGENTS.md (вносит владелец, файл не трогался)

Блоки ниже на английском, потому что AGENTS.md написан по-английски. Каждый блок — готовая вставка.

## Что в AGENTS.md сейчас верно

Проверено: пути и команды, которые упоминает AGENTS.md (`scripts/check-test-policy.cjs`, `scripts/check-android-publication.cjs`, `dependency-policy/android-publication-review.json`, `TESTING.md`), существуют. В `app/src-tauri/src` нет ни одного `#[cfg(test)]`. `test` и `test:e2e` в `app/package.json` оба равны `playwright test`. Неверных утверждений не найдено.

## 1. Указатель на архитектуру (одна строка)

Вставить в AGENTS.md, например в начало раздела «Behavioral tests are end-to-end only» или отдельным абзацем:

```
Architecture, data flow, module boundaries and conventions: see [Docs/architecture.md](Docs/architecture.md).
```

## 2. Команды, которых нет в AGENTS.md и TESTING.md

Вставить отдельным разделом (команды взяты из уже зелёных прогонов):

```
## Focused native checks

Run one native journey (exact name):
`cargo test --locked --manifest-path app/src-tauri/Cargo.toml --features native-e2e --test native_e2e -- <test_name> --exact`

Run the audit journeys (prefix `audit_`):
`cargo test --locked --manifest-path app/src-tauri/Cargo.toml --features native-e2e --test native_e2e -- audit_`

Clippy without the `native-e2e` feature (run in addition to the `native-e2e` variant in TESTING.md):
`cargo clippy --locked --manifest-path app/src-tauri/Cargo.toml --lib --all-targets -- -D warnings`
```

## 3. Переменные окружения (только имена)

Вставить, если владелец хочет держать их в AGENTS.md. Значения сюда не пишем:

```
## Environment variables

- TELEGRAM_DRIVE_LOG_LEVEL: log verbosity (app_log.rs).
- TELEGRAM_DRIVE_SAFE_RENDERING: Linux safe-rendering mode (linux_startup.rs).
- TELEGRAM_DRIVE_PACKAGE_MANAGER: install-source hint read by installation.rs; set by the Arch launcher script (checked by scripts/verify-arch-package.sh).
- TELEGRAM_DRIVE_STARTUP_SMOKE_ROOT, TELEGRAM_DRIVE_STARTUP_SMOKE_TOKEN, TELEGRAM_DRIVE_SMOKE_DISPOSABLE_USER: packaged startup smoke only (startup_smoke.rs). The smoke path requires DISPOSABLE_USER to be set to 1; never point it at a real profile.
- SQLITE_ENABLE_FTS5: set by .cargo/config.toml [env]; do not set it by hand.
```

## 4. Подводные камни

```
## Pitfalls

- The docs folder is `Docs/` (git tracks that name). On Windows `docs/` is the same folder, but commit and link with `Docs/`.
- Locales live in `app/src/i18n/locales/` (24 JSON files), not `app/src/locales/`.
- SQLite schema version is 6 (`APPLICATION_SCHEMA_VERSION` in app/src-tauri/src/db_migrations.rs). A new persistent table needs a new `install_*` / `validate_*` migration pair with a `pre-migration-v<N>` backup; the next one is 7.
- grammers is pinned to rev d07f96f and patched locally in app/src-tauri/vendor/grammers-mtsender. Read its PROVENANCE.md before changing the rev or the patch.
- Some Android-related files are already tracked by git (for example app/src-tauri/src/android_security.rs and app/src/services/androidReauthentication.ts). Being tracked does not make them publishable; run scripts/check-android-publication.cjs before any push.
```

## 5. Указатели на тесты

```
## Test locations

- Browser E2E (Playwright): app/tests/e2e/; visual snapshots: app/tests/visual/__screenshots__/.
- Native E2E: app/src-tauri/tests/native_e2e.rs (+ tests/native_e2e/); fixture commands: app/src-tauri/src/native_e2e.rs; child-process driver: app/src-tauri/test-support/native_e2e_driver.rs.
```

## 6. Подраздел «Правка без автопилота»

Внимание: файла `.autopilot/PROGRESS.md` сейчас нет (его нет ни в git, ни на диске). Перед вставкой владелец либо создаёт этот файл, либо меняет путь в строке.

```
## Edits outside Autopilot

A normal session that is not an Autopilot run records its work in `.autopilot/PROGRESS.md`.
```

## 7. Подраздел «История git»

Проверено по `git log`: в последних 40 коммитах 8 несут `Autopilot-Run`, а `Requirements` есть только у 4 из них. Поэтому формулировка без «всегда».

```
## Git history

Commits made by an Autopilot run carry an `Autopilot-Run: <run id>` trailer, and often a `Requirements: <R-ids>` trailer. Commit subjects in a run start with the ticket id, for example `T06: ...` or `F1: ...`. To list a run's commits: `git log --grep="Autopilot-Run"`.
```

## Что не вносилось

- Нет смысла дублировать команды из TESTING.md (npm ci, build:verify, cargo fmt, check-test-policy, check-app-security): они там уже есть.
- Нет описания внутреннего устройства `.autopilot/` — это не нужно агенту, который работает с кодом.
