# F1 — Ремонт ветки по ревью

**Требования:** R03, R10, R13, R32
**Зависит от:** —
**Зона:** `app/src-tauri/src/upload_publication.rs` · `app/src-tauri/src/transcode.rs` · `app/src-tauri/src/transfer_engine.rs` · `app/src-tauri/tests/native_e2e.rs` · `CHANGELOG.md`
**Волна:** 7
**Ревью:** да — ремонт ветки
**Модель:** сильная
**Класс:** обычный
**Риск:** высокий
**Причина класса:** точечные правки по находкам ревью ветки: сравнение токена, валидация id, cfg, тест, changelog
Целевая проверка: `cargo test --locked --manifest-path app/src-tauri/Cargo.toml --features native-e2e --test native_e2e -- audit_`

## Что должно заработать

Пять находок ревью всей ветки с меткой «fix now» закрыты, ничего сверх них.

## Критерии приёмки (находки ревью, дословно)

- [ ] 1. `upload_publication.rs:53` · `current_upload_id` используется только в `native_e2e.rs:59` (dead_code под -D warnings) · повесить `#[cfg(feature = "native-e2e")]`; `cargo clippy --locked --manifest-path app/src-tauri/Cargo.toml --lib --all-targets -- -D warnings` (без feature) зелёный.
- [ ] 2. `transcode.rs:2102` и `:2185` · HLS-токен через `==` · `constant_time_eq::constant_time_eq(t.as_bytes(), token_data.token.as_bytes())` как в `server.rs:712`; E2E `audit_stream_token_hls_*`: неверный токен той же длины → отказ (если HLS-путь достижим в фикстуре; иначе сказать в отчёте).
- [ ] 3. `transfer_engine.rs:276` · `TransferEnqueueRequest::validate` проверяет только длину ≤128 · вызвать `validate_transfer_id` (из `commands/fs/transfer_support.rs`) при постановке в очередь; E2E `audit_transfer_id_enqueue_*`: id `../x` отклонён при постановке.
- [ ] 4. `tests/native_e2e.rs:12315` `audit_limits_sync_accepts_a_3_gb_file_for_a_premium_account` · `unwrap_or_default()` + `!contains` проходит на пустом результате · перед проверкой assert `result["action"] == "upload"` (как в соседнем тесте `:12253`).
- [ ] 5. `CHANGELOG.md` · записей по сборке нет · раздел Unreleased (или 4.3.x по стилю файла): лимиты 2 ГБ / 4 ГБ Premium и единая политика, сироты синхронизации, FLOOD_WAIT при скачивании, проверка целостности SHA-256, проверка transfer_id и импорт через прокси, стабильный random_id на мобильных, токены стрима за постоянное время, удалён path-clean.
- [ ] fmt, clippy (с feature и без), `node scripts/check-test-policy.cjs` зелёные
