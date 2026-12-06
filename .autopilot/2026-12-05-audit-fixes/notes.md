# Заметки разведки (2026-12-05)

Пути от `app/src-tauri/`. Номера строк — на `69da9b1`.

## Синхронизация (A01)
- Откат: `src/sync_engine/executor.rs:703-716` — `let _ = delete_remote(app, pair.channel_id, message_id, account).await;` при `current_hash != local.hash`. `delete_remote` — `executor.rs:380`.
- Ошибка дубля: `fn insert_remote_file`, `src/sync_engine/mod.rs:1031-1049` («Multiple Telegram messages map to the same sync path …»); пропускается, если `preferences.ignores(path)`.
- SQLite `src/db.rs:296-354`: `sync_settings`, `sync_pairs`, `sync_state(pair_id, relative_path, local_hash, remote_hash, file_size, local_mtime, remote_date, message_id, sync_status)`, `sync_log`. Миграции — `db_migrations::sync_migration_record()`.
- `journal_upload` (`mod.rs:1836`) пишет message id только после совпадения хеша — сирота при откате не записывается нигде.
- `with_flood_wait` `executor.rs:157-200` — правильный образец ожидания FLOOD.

## Публикация загрузки (A02)
- Цикл: `src/commands/fs/upload.rs:500-584`; мобильная ветка 523-527 — `client.send_message(&peer, message.clone())`, повтор на любую ошибку.
- grammers (git `Lonami/grammers` rev `d07f96f`, исходник в `~/.cargo/git/checkouts/grammers-2861ac880138ee45/d07f96f`): `send_message` всегда вызывает `generate_random_id()` (`grammers-client/src/client/messages.rs:497`) — вызывающий не может задать random_id. Подтверждает A02.
- Десктоп: `src/upload_publication.rs` — task-local `ATTEMPT`, `with_upload_id(id, replay, work)` (`#[cfg(desktop)]`, :32), `send()` :98-129, `publish_with(random_id, …)` :131 строит `messages.SendMedia{random_id}`; `RANDOM_ID_DUPLICATE` → понятная ошибка :184-190.

## Потоковая расшифровка (A03)
- `decrypt_chunk_at` — `src/crypto/envelope/decrypt_reader.rs:59`; AAD связывает индекс и смещение чанка.
- Вызов: `src/server.rs:605-625` — ошибка → `ErrorUnprocessableEntity` (422) посреди потока; усечение → 502.
- E2E-образец: `tests/native_e2e.rs:2952` (`protected_media_http_delivers_full_and_seeked…`), порча через `fixture.write("protected.bin", …)` :3009-3034; переставленный чанк в негoлдeн-тесте `tdenc2_golden_corruption…` :8329/8353. Команды фикстур: `src/native_e2e.rs` (`start_media_fixture` ~4103, `fixture_encrypt` ~4655). Хелперы `Backend`/`Fixture` — `tests/native_e2e.rs:15-170`.

## Скачивание (A04)
- `src/commands/fs/download.rs:263-290` — `backoff_ms(0, …)` (attempt всегда 0), FLOOD не распознаётся; бюджет `net_config.retry_attempts()`; продолжение `iter_download(&media).skip_chunks(n)`.
- Общий хелпер: `flood_wait_seconds(&str) -> Option<u64>` `src/commands/utils.rs:190`; `map_error` :170 нормализует в `FLOOD_WAIT_N`.
- Загрузки: `secs.min(300)` + `wait_for_telegram_cooldown` (`upload.rs:571, 961`, `remote_upload.rs:917`, `api_routes.rs:1831`).
- Завершение: `.tdpart` от `download_partial_path` (`transfer_support.rs:304`), `sync_all` 330-336, сверка размера 338-358, `publish_download_file` (`commands/download_destination.rs`, rename :218).

## transfer_id (A05)
- Путь из id: `remote_upload.rs:331` `tg_drive_{id}.tmp`, `:597` `tg_drive_encrypted_{id}` + `create_dir_all`.
- Команды с id: `upload.rs:5,121,162,211,283,658,1002`; `remote_upload.rs:176,218`; `download.rs:12` (поле запроса). Валидатора нет; образец — проверка `file_key` в `fmp4_remux.rs:457`. Место для хелпера — `commands/fs/transfer_support.rs`.

## Импорт по URL и прокси (A06)
- `validated_remote_get` `remote_upload.rs:117-169`: `resolve_public_remote_addrs` (~80-103) → `resolve_to_addrs(host, &addrs)`; прокси `reqwest::Proxy::all(effective_proxy_url)`.
- Прокси всегда `socks5://` (`src/vpn_optimizer.rs:336-360`, `NetworkConfig.proxy`), http/https — через локальный мост `socks5://127.0.0.1:{port}`. Как reqwest сочетает `resolve_to_addrs` с SOCKS — не проверено.

## Токены (A07)
- `server.rs:711` `!=`, `fmp4_remux.rs:452` `==`. Образец: `constant_time_eq::constant_time_eq(a.as_bytes(), b.as_bytes())` (`share_routes.rs:552`, крейт `constant_time_eq = "0.3"`).

## Лимиты (A08/I02)
- `crypto/policy.rs:84` `TELEGRAM_MAX_FILE_SIZE = 2_000_000_000`, `:87` `MAX_CIPHERTEXT_SIZE`; `api_routes.rs:8,1667`; `sync_engine/executor.rs:21` `TELEGRAM_MAX_FILE_BYTES` (`validate_upload_size` 23-27); `sync_engine/preview.rs:272` текст; `commands/fs/folder_tools.rs:3` `MAX_ZIP_SOURCE_BYTES = 2_147_483_648` (:107, :160); `remote_upload.rs:292, 474, 490, 552`.
- Фронт: `app/src/hooks/useFileUpload.ts:486` (`'2 GB'`), `app/src/services/transferError.ts:9`, ключ `limits_answer` во всех локалях.
- `get_me()`: `commands/auth.rs`, `commands/utils.rs:41`, `workspace/account.rs:470` и др.; используется только `bare_id()`. `AccountGuard` (`workspace/account.rs:428`). grammers `User.raw` — `tl::enums::User::User(u)` с полем `u.premium: bool` (флаг 28); готового `is_premium()` нет.

## Целостность (I04)
- Простые загрузки хеш содержимого не считают. Зашифрованные: SHA-256 открытого текста в финальной записи конверта, сверяется в `decrypt_reader.rs:22`.
- `file_inventory` (`db.rs:363`) без хеша. Подписи видео — пользовательский текст (`desktop_video_upload::caption`), метаданных в подписях нет.
- «Проверка хранилища» сегодня — `commands/storage_insights.rs` (`large/old/duplicates` по имени+размеру), целостность не проверяет.

## Прочее
- `path-clean` (`Cargo.toml:83`) не используется ни в одном `.rs`.
- Команды проверки: см. `interfaces.md`.
