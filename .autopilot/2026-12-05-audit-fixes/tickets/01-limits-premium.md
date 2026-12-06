# 01 — Единая политика лимитов, Premium 4 ГБ, удаление path-clean

**Требования:** R14, R15, R16, R31, R32
**Зависит от:** —
**Зона:** `app/src-tauri/src/crypto/policy.rs` · `app/src-tauri/src/sync_engine/executor.rs` · `app/src-tauri/src/sync_engine/preview.rs` · `app/src-tauri/src/commands/fs/folder_tools.rs` · `app/src-tauri/src/commands/fs/remote_upload.rs` · `app/src-tauri/src/api_routes.rs` · `app/src-tauri/src/workspace/account.rs` · `app/src-tauri/src/commands/auth.rs` · `app/src-tauri/Cargo.toml` · `app/src-tauri/Cargo.lock` · `app/src/hooks/useFileUpload.ts` · `app/src/services/transferError.ts` · `app/src/locales/` · `app/src-tauri/tests/native_e2e.rs` · `app/src-tauri/src/native_e2e.rs`
**Волна:** 1
**Ревью:** да — фундамент
**Модель:** обычная
**Класс:** обычный
**Риск:** обычный
**Причина класса:** сведение констант в одну функцию и флаг аккаунта, по образцу существующего кода
Целевая проверка: `cargo test --locked --manifest-path app/src-tauri/Cargo.toml --features native-e2e --test native_e2e -- audit_`

## Что должно заработать

Лимит размера файла задан в одном месте и зависит от того, есть ли у аккаунта Telegram Premium: 2 000 000 000 байт обычно, 4 000 000 000 с Premium. Синхронизация, загрузка, импорт по URL, REST API и архивация папки берут лимит оттуда. Папка, чьи исходники больше лимита, отклоняется до создания ZIP. Флаг Premium берётся из `get_me()` и хранится с аккаунтом. Неиспользуемая зависимость `path-clean` удалена.

## Из брифа, дословно

> «лимит «2 ГБ» задан в четырёх местах и с двумя разными значениями (2 000 000 000 и 2 147 483 648)»
> «папка на 2,05 ГБ проходит проверку ZIP и падает уже на загрузке. Для I01/I02 нужна одна политика лимитов»
> «зависимость `path-clean` объявлена, но в коде не используется»
> «Premium-пользователи без причины ограничены 2 ГБ. Брать флаг `premium` из `users.getFullUser`/self и одну политику лимитов (вместе с A08)»

## Разделы спецификации

Истории 14, 15, 16, 17, 18, 18.1, 18.2; Решения «Лимиты»; interfaces.md «Политика лимитов», «Флаг Premium».

## Критерии приёмки

- [ ] E2E `audit_limits_*`: файл 3 ГБ (разреженный) принят для аккаунта с Premium и отклонён для обычного; текст ошибки содержит «2 GB» и «4 GB»
- [ ] E2E: исходники папки суммой больше лимита отклоняются до архивации (архив не создаётся)
- [ ] E2E: синхронизация и импорт по URL применяют тот же лимит, зависящий от Premium
- [ ] В Rust нет других определений лимита Telegram, кроме политики в `crypto/policy.rs`; `MAX_CIPHERTEXT_SIZE` равен лимиту Premium
- [ ] `path-clean` отсутствует в `Cargo.toml` и `Cargo.lock`, сборка зелёная
- [ ] Строки справки о лимите во всех локалях упоминают 2 ГБ и 4 ГБ с Premium; `npm run i18n:check --prefix app` зелёный
- [ ] fmt, clippy и `node scripts/check-test-policy.cjs` зелёные
