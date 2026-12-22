<!-- autopilot:progress -->
# Telegram-Drive — что осталось

Последняя сборка: `.autopilot/2026-12-05-audit-fixes/` — закрыты находки аудита A01–A09, Premium 4 ГБ (I02) и проверка целостности SHA-256 (I04).

## Договорились — не пересматривать

- I01 (файлы больше 2 ГБ частями), I03 (дедупликация), I05 (параллельное скачивание) — следующей сборкой: «ok» на предложение разделить (брифинг, вопрос 1)
- Импорт по URL через прокси: резолв локально, проверка IP, прокси получает IP; без локального DNS — понятная ошибка («ok», брифинг, вопрос 3) — `Docs/adr/0006`
- Лимиты: 2 000 000 000 байт обычно, 4 000 000 000 с Premium, одна политика — `Docs/adr/0003`
- Хеш SHA-256 только в локальной БД, не в подписи сообщения (решено за пользователя) — `Docs/adr/0004`
- Проверка целостности по запросу, не фоновая (решено за пользователя) — `Docs/adr/0005`

## Не доделано

- I01, I03, I05 — R17–R30, R33, R36 (см. выше)
- Фоновая проверка всего хранилища (I04) — нет, только по одному файлу
- Приёмка на Android-устройстве и с живым Telegram: мобильная ветка стабильного random_id не компилировалась здесь; FLOOD_WAIT, RANDOM_ID_DUPLICATE, флаг Premium проверены только фикстурами
- Браузерный E2E (Playwright) после этой сборки не запускался

## Известные баги

- Проверка целостности fail-open: ошибка чтения базы хешей = «хеш неизвестен», файл скачивается без сверки
- Проверка зашифрованного файла с парольной фразой даёт общую ошибку, фразу не спрашивает
- Флаг Premium только в памяти; после входа по коду без 2FA узнаётся при первой проверке соединения — первая загрузка 2–4 ГБ может быть ложно отклонена
- Сироты синхронизации: «сообщения нет» распознаётся по тексту ошибки; строки удалённой пары не чистятся; каждая неудача пишет строку в журнал
- Нет E2E: изоляция пар в sync_orphans, апгрейд БД v4→v6, порча на пути whole_file в /stream, хеш после импорта по URL, проверка по конверту

## Правки без автопилота

<!-- дата — что — почему; пишет обычная сессия, следующая сборка разбирает -->
- 2026-12-06 — документация по аудиту Gemini: в app/bundle-budget.json ссылки на удалённые отчёты DESKTOP_4.1.3–4.1.5 заменены указанием на коммит b6b2f27; TESTING.md и AGENTS.md — один JS-проект (app/package.json); Docs/RELEASE_ACCEPTANCE.md — пометка, что статусы относятся к 4.0.0, а решения по 4.3.0 нет — устаревшие формулировки вводили в заблуждение
- 2026-12-06 — Vorarbeit Android → transfer_engine: neues transfer_conditions.rs (Rust-Port von androidTransferPolicy.ts), claim_ready_jobs hält Jobs bei blockierenden Gerätebedingungen zurück; Desktop übergibt None (unverändert). Native-E2E device_conditions_hold_queued_transfers_until_the_device_allows_them. Offen: Android-Toolchain fehlt auf dem Rechner; cfg-Gate, JNI-Umgebung im Scheduler, Wartegrund in der UI, Entfernen der TS-Queue
- 2026-12-06 — Автозапуск: tauri-plugin-autostart 2.7.0, команды cmd_get/set_launch_at_login (desktop_preferences.rs), запуск с --launched-at-login уходит в трей при фоновом режиме; переключатель в DesktopBehaviorSettings, 3 строки ×24 локали; Playwright launch-at-login.spec.ts. Playwright 193/194, единственный провал — визуальный gallery-japanese-cjk, падает и на чистом main (шрифт этой машины). Не проверено: реальный вход в систему на Windows/macOS, cargo deny (нет локально)
- 2026-12-06 — Релиз 4.4.0: версия поднята во всех пяти файлах, CHANGELOG [4.4.0]; release.yml выкладывает Telegram.Drive_<ver>_x64-portable.zip (тот же проверенный exe, что ставит NSIS; аттестуется вместе с остальными); README — ссылки v4.4.0, переносные Windows/macOS (.app.tar.gz), автозапуск, честно про отсутствие APK; RELEASE_ACCEPTANCE — строка ручной проверки автозапуска и переносных сборок. Не сделано: Android APK (нет SDK/NDK на машине); переносной zip в CI не запускается отдельным smoke-тестом
- 2026-12-06 — Релиз 4.4.0 блокировал native-тест audit_download_flood_wait_cancel_during_the_wait_stops_without_publishing (падал в Linux CI с момента появления). Диагностика: первый запрос к Telegram на Linux-раннере идёт через ~25 с после старта загрузки (похоже на тайм-аут D-Bus), отмена срабатывает через 0,4 с после FLOOD_WAIT. Тест теперь считает время от ответа FLOOD_WAIT. Не разобрано: откуда 25 с до первого запроса на Linux CI
- 2026-12-06 — Ребрендинг в Glidebox: новое лого (мятный самолётик заходит в открытый лоток, тёмный фон; выбран из 4 вариантов) в app/public/logo.svg, Docs/assets/logo.svg, icons/icon-source.svg; иконки всех платформ перегенерированы `tauri icon` (Android-иконки — только локально, icons/android в .gitignore). Видимое имя «Telegram Drive» → «Glidebox» в 24 локалях, UI, заголовке окна, трее, странице общего доступа, сообщениях Rust. Намеренно не тронуто: identifier (папка профиля), productName (папка установки NSIS, запись автозапуска, имена файлов релиза, README-ссылки), метка канала [telegram-drive-folder], формат сообщения синхронизации настроек, NSIS-сообщения установщика, документация
- 2026-12-06 — productName → Glidebox (по решению владельца: старая версия почти нигде не установлена): имена установщиков/архивов/SBOM, macOS Glidebox.app, переносной Glidebox.exe, Arch-пакет glidebox-bin (replaces/conflicts telegram-drive-bin, /usr/bin/glidebox, /usr/lib/glidebox), заголовок релиза, NSIS-сообщения, README/Docs/гайды. Оставлено: identifier com.mraibo.telegramdrive (данные), имена логов, staging, крипто-константы, TELEGRAM_DRIVE_* переменные, метка [telegram-drive-folder], имя репозитория. Не проверено: реальная сборка установщиков и Arch-пакета (только в CI), миграция автозапуска и старой папки установки Windows — вручную
- 2026-12-06 — Полное переименование (владелец: данных ещё нет): identifier com.mraibo.glidebox (legacy-миграция из com.cameronamer.telegramdrive сохранена), keyring-сервисы, TELEGRAM_DRIVE_* → GLIDEBOX_*, glidebox.log, staging, метка [glidebox-folder], метка settings-sync, HKDF/AAD-метки TDENC2 и хранилища (несовместимо с файлами 4.4.0), Docs/Glidebox.html, desktop-файл com.mraibo.glidebox.desktop. Оставлено: LICENSE (атрибуция исходного проекта), vendor grammers, Android-код и Android-скрипты (не собрать здесь), ссылки на github.com/mrAibo/Telegram-Drive и Pages (до переименования репозитория). packaged-startup.e2e: «Windows smoke retries a transient profile database lock» падает и на чистом main (EPERM на этой машине)

## 2026-12-07 — Screenshots retaken for Glidebox (normal session)
- README screenshots (7) and product-page dashboard/folders retaken from the browser fixture with demo files; video.webp title bar text replaced. Android phone images still show the old name (no Android toolchain here).
- macOS HEIC memory test: the compression hypothesis was refuted. With the noise fill, macOS Intel also failed with HEIC_DECODE_DEADLINE, so the change was reverted. The root cause is still open; the next step is a diagnostic run that logs the peak RSS the parent sees.
- macOS HEIC memory test, root cause: the diagnostic run showed the OS peak RSS of the helper at 998 MB on ARM and 920 MB on Intel. The helper touches 1032 MiB, and macOS keeps 80–160 MB of it out of RAM, so the 1 GiB limit was never reached. The helper now allocates 1536 MiB on macOS; Windows and Linux are unchanged because the denied-allocation check allows only +8 MiB. The heic_status output stays in the failure message.
- 2026-12-07 — Release 5.0.0 (Glidebox): version 5.0.0 in all five files, CHANGELOG [5.0.0], README links to v5.0.0 with Glidebox_ file names, RELEASE_ACCEPTANCE says current version 5.0.0 with no owner decision yet. Major version because there is no migration from Telegram Drive 4.4.0.
- 2026-12-07 — Repository renamed to mrAibo/Glidebox (by the owner): links to GitHub and Pages (mraibo.github.io/Glidebox) updated in the app, the updater endpoint, the README, docs, the site, sitemap/robots, PKGBUILD and the E2E expectations; git remote updated. Left unchanged: Android scripts pending review (APK name Telegram-Drive-v…), the upstream link in LICENSE, the old Arch package names in conflicts/replaces, the .autopilot history.
- 2026-12-22 — Пункты 1–6 аудита: REST-загрузка через upload_publication::publish_retrying (один random_id на все попытки); /files/bulk проверяет папки до обращения к Telegram (INVALID_FOLDER_ID, TARGET_FOLDER_REQUIRED); перенос и удаление пачками по 100 (file_ops.rs: move_in_batches/delete_in_batches, код [MOVE_PARTIAL] для интерфейса); executor.rs отзывает загруженное сообщение и при ошибке хэша, и при смене аккаунта; transfer_engine.rs пропускает нечитаемую запись; serde_json 1.0.157, vite 7.3.8, semver 6.3.2. Тесты: audit_message_batches_*, audit_publication_rest_retry_*, audit_rest_bulk_*, audit_sync_orphan_file_removed_*, audit_transfer_store_opens_*, Playwright «a partly finished move…». Не проверено: настоящий Telegram, смена аккаунта во время синхронизации отдельным тестом
- 2026-12-22 — Релиз 5.0.1 (исправления аудита 1–6): версия поднята во всех пяти файлах, CHANGELOG [5.0.1], ссылки README на v5.0.1, RELEASE_ACCEPTANCE — текущая версия 5.0.1, решения владельца по ручной приёмке нет. Настоящий Telegram не проверялся
