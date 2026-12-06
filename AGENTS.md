# Repository Agent Instructions

Architecture, data flow, module boundaries and conventions: see [Docs/architecture.md](Docs/architecture.md).

## Behavioral tests are end-to-end only

Use end-to-end regression tests for future work. Do not add or restore unit-test suites, Vitest, Testing Library, inline Rust test modules, or Android JVM unit tests. `npm test` and `test:e2e` in `app/package.json` (the only JavaScript project) run the same E2E suite; native journeys run through the dedicated `native_e2e` target. See [TESTING.md](TESTING.md) for commands and coverage boundaries.

Exercise user-visible browser journeys, native child-process/HTTP/storage lifecycles, or Android device journeys. Test through application boundaries; renaming an isolated function test to E2E does not meet this policy. External Telegram boundaries may use controlled fixtures, but describe that limitation and keep required real-device/sandbox release acceptance.

Preserve account isolation, encrypted-data integrity and recovery, transfer behavior, and release protections when changing test coverage. Add the relevant E2E regression before fixing a behavior bug. Keep type checking, formatting, linting, security/dependency/configuration checks, localization checks, bundle budgets, and platform builds. These static checks are separate from behavioral testing and must not be removed as part of an E2E-only policy.

Run `node scripts/check-test-policy.cjs` before handing off testing changes. Never report skipped, unrun, fixture-only, or unavailable device/platform checks as passed. Passing suites are evidence for the exercised journeys, not a guarantee of perfect software.

## Android publication is binaries only

Android project and source files must remain local and must never be committed to or uploaded to GitHub. This includes Android build configuration, native project files, generated project folders, and Android test projects. Only compiled Android binaries may be uploaded, as assets in the separate Android GitHub release. Signing keys and credentials must always remain private.

Local branch merges are allowed; they do not authorize a push or publication of Android project files. Before any future GitHub push, inspect the complete outgoing commits for Android project files, including changes in shared application files. Do not assume that an existing tracked file or a local merge makes Android source eligible for publication. `node scripts/check-android-publication.cjs` inspects tracked files and every outgoing commit and must pass before a push; it refuses Android project files and any Android-related path that is not listed in `dependency-policy/android-publication-review.json`. Paths listed there as pending are reported on every run and are not approved by the check; only the repository owner moves a path to the permitted list.

## Focused native checks

Run one native journey (exact name):
`cargo test --locked --manifest-path app/src-tauri/Cargo.toml --features native-e2e --test native_e2e -- <test_name> --exact`

Run the audit journeys (prefix `audit_`):
`cargo test --locked --manifest-path app/src-tauri/Cargo.toml --features native-e2e --test native_e2e -- audit_`

Clippy without the `native-e2e` feature (run in addition to the `native-e2e` variant in TESTING.md):
`cargo clippy --locked --manifest-path app/src-tauri/Cargo.toml --lib --all-targets -- -D warnings`

## Environment variables

- TELEGRAM_DRIVE_LOG_LEVEL: log verbosity (app_log.rs).
- TELEGRAM_DRIVE_SAFE_RENDERING: Linux safe-rendering mode (linux_startup.rs).
- TELEGRAM_DRIVE_PACKAGE_MANAGER: install-source hint read by installation.rs; set by the Arch launcher script (checked by scripts/verify-arch-package.sh).
- TELEGRAM_DRIVE_STARTUP_SMOKE_ROOT, TELEGRAM_DRIVE_STARTUP_SMOKE_TOKEN, TELEGRAM_DRIVE_SMOKE_DISPOSABLE_USER: packaged startup smoke only (startup_smoke.rs). The smoke path requires DISPOSABLE_USER to be set to 1; never point it at a real profile.
- SQLITE_ENABLE_FTS5: set by .cargo/config.toml [env]; do not set it by hand.

## Pitfalls

- The docs folder is `Docs/` (git tracks that name). On Windows `docs/` is the same folder, but commit and link with `Docs/`.
- Locales live in `app/src/i18n/locales/` (24 JSON files), not `app/src/locales/`.
- SQLite schema version is 6 (`APPLICATION_SCHEMA_VERSION` in app/src-tauri/src/db_migrations.rs). A new persistent table needs a new `install_*` / `validate_*` migration pair with a `pre-migration-v<N>` backup; the next one is 7.
- grammers is pinned to rev d07f96f and patched locally in app/src-tauri/vendor/grammers-mtsender. Read its PROVENANCE.md before changing the rev or the patch.
- Some Android-related files are already tracked by git (for example app/src-tauri/src/android_security.rs and app/src/services/androidReauthentication.ts). Being tracked does not make them publishable; run scripts/check-android-publication.cjs before any push.

## Test locations

- Browser E2E (Playwright): app/tests/e2e/; visual snapshots: app/tests/visual/__screenshots__/.
- Native E2E: app/src-tauri/tests/native_e2e.rs (+ tests/native_e2e/); fixture commands: app/src-tauri/src/native_e2e.rs; child-process driver: app/src-tauri/test-support/native_e2e_driver.rs.

## Edits outside Autopilot

A normal session that is not an Autopilot run records its work in `.autopilot/PROGRESS.md`.

## Git history

Commits made by an Autopilot run carry an `Autopilot-Run: <run id>` trailer, and often a `Requirements: <R-ids>` trailer. Commit subjects in a run start with the ticket id, for example `T06: ...` or `F1: ...`. To list a run's commits: `git log --grep="Autopilot-Run"`.
