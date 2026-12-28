# Архитектура WBS Mail (0.1.9)

Краткая и актуальная карта проекта. История решений по версиям — в репозитории разработки; здесь только то, как всё устроено сейчас.

## Состав репозитория

| путь | назначение |
|---|---|
| `crates/mail-domain` | модель писем, ящиков, папок, запросов и результатов отправки |
| `crates/mail-store` | SQLite-хранилище: аккаунты, письма, папки, FTS5-поиск, очередь исходящих |
| `crates/mail-protocol` | IMAP, SMTP, MIME, OAuth 2.0 + PKCE, `SecretStore` (Windows Credential Manager через `keyring`) |
| `crates/mail-sync` | `Engine`: синхронизация папок, единая лента, действия над письмами, отправка и outbox |
| `crates/mail-cli` | служебная командная строка для разработки |
| `apps/desktop/src-tauri` | Tauri 2-оболочка: команды, системные уведомления, автообновление, интеграция Android |
| `apps/desktop/src` | интерфейс: React 19 + TypeScript + Vite 8 |
| `apps/desktop/installer` | фирменный мастер установки Windows: WPF-оболочка (ANS, палитра WBS), лицензия и сборка вокруг NSIS-payload |
| `docs/screens` | скриншоты для README |

## Движок и данные

- `Engine` работает поверх `Store` (SQLite) и `MailBackend`. В приложении используется `ImapBackend` (реальные IMAP/SMTP-серверы); `MockBackend` остаётся только в тестах и CLI.
- База на Windows: `%APPDATA%\ru.wopblockstudio.mail\wbs-mail.sqlite3`. Настройки интерфейса — в `localStorage` WebView.
- Пароли приложений и OAuth-токены на Windows хранятся в Windows Credential Manager (служба `wbs-mail`) через `KeyringSecretStore`; в SQLite и журналы не попадают.
- Секреты OAuth-приложений провайдеров задаются переменными окружения `WBSMAIL_*_CLIENT_ID` / `_CLIENT_SECRET` и в сборку не встраиваются.
- Соединения с почтой — только TLS/STARTTLS.

## Tauri-оболочка (Windows)

`AppState` (`apps/desktop/src-tauri/src/lib.rs`) содержит `real_engine: Option<Arc<Engine>>` и `real_support_note`.

- На Windows движок открывается при старте на `wbs-mail.sqlite3`. База может быть пустой: тогда bootstrap возвращает `accounts: []`, и интерфейс показывает экран знакомства с предложением подключить почту.
- `active_engine()` возвращает движок или понятную платформенную заметку.
- Демо-движка и демо-базы больше нет. Устаревший файл `wbs-mail-demo.sqlite3` (и его `-wal`/`-shm`) удаляется при старте.
- `Bootstrap { accounts, version, real_accounts_supported, real_accounts_note }` — стартовые данные интерфейса.

Основные команды: `get_bootstrap`, `list_inbox`, `open_message`, `set_seen`, `set_flagged`, `mark_answered`, `archive_message`, `trash_message`, `delete_forever`, `sync_all`, `send_mail`, `list_outbox`, `flush_outbox`, `notify_incoming_mail`, `read_local_files`, `get_autostart`, `set_autostart`, `open_notification_settings`, `set_glass_tint`, `set_app_logo`, `set_tray_behavior`, `list_provider_presets`, `connect_account_password`, `remove_account`, `oauth_start`, `oauth_status`, `oauth_reopen`, `oauth_cancel`, `open_external_link`, `check_for_update`, `install_update`.

### Подключение ящика

1. Мастер `ConnectWizard.tsx` показывает пресеты (Gmail, Яндекс Почта, VK Mail / Mail.ru, Outlook / Microsoft 365, iCloud, Yahoo, свой IMAP/SMTP). В `PROVIDER_GUIDES` для каждого сервиса заданы свой placeholder, короткая подсказка и кнопка официальной страницы пароля приложения (Google, Яндекс ID, Mail.ru, Apple Account, Yahoo); для Gmail, iCloud и Yahoo показывается неблокирующее предупреждение о формате пароля. При смене сервиса введённый пароль очищается.
2. Пароль приложения проверяется входом IMAP до сохранения. Для встроенных сервисов (всё, кроме «Другой почты») он предварительно очищается от пробелов, переносов и невидимых символов (дефисы в пароле Apple сохраняются); для своей почты остаётся `trim()`. Только после успешной проверки аккаунт пишется в SQLite, секрет — в Credential Manager, затем запускается первая синхронизация. Ошибки входа `friendly_connect_message` переводит в понятные тексты по сервисам: Яндекс (пароль приложения, IMAP, пауза 2–3 часа), Mail.ru/VK (пароль внешнего приложения, телефон, полный доступ), iCloud, Yahoo, Outlook и «Другая почта».
3. OAuth 2.0 + PKCE открывает системный браузер, ждёт ответ на `127.0.0.1:53682` и сохраняет токены в Credential Manager. Вкладка «Вход через браузер» показывается только когда для провайдера заданы переменные окружения и платформа не Android. Outlook без настроенного OAuth показывает понятное пояснение, что вход возможен только через браузер и пока не настроен, без технических имён переменных.
4. Удаление ящика стирает его локальный кеш, очередь и секрет; письма на сервере не затрагиваются. После удаления последнего ящика снова открывается экран знакомства.

### Уведомления

- Windows: WinRT toast через `tauri-winrt-notification`; AUMID `ru.wopblockstudio.mail` регистрируется в HKCU, иконка-штемпель пишется в папку данных. Клик открывает письмо (`mail:notification-tap`).
- Android: `MainActivity.kt` показывает уведомление через `NotificationCompat` с фирменной разметкой; payload не содержит демо-признаков.
- Тумблер «Показывать уведомления о новых письмах» (default true, «Настройки → Уведомления») хранится в `ui-prefs.json` (`notifications`) и localStorage (`wbs-mail-notifications`). При выключенных уведомлениях `handleArrivals` не вызывает системный показ, но id письма всё равно помечается обработанным; на Android разрешение запрашивается только при включённых уведомлениях.

### Трей, закрытие и автозапуск (Windows)

- Трей `wbs-mail-tray` (`setup_tray`, `#[cfg(not(target_os = "android"))]`): меню «Открыть WBS Mail» (`tray-open`) / «Выйти» (`tray-quit`), левый клик открывает окно (`show_menu_on_left_click(false)`). Иконка трея — `icons/tray-32.rgba` (32×32 RGBA, `Image::new_owned`), при смене логотипа `set_app_logo` обновляет и её.
- `CloseRequested` для окна `main`: если `minimize_to_tray` включён и приложение не завершается (`!quitting`), вызываются `prevent_close()` и `window.hide()`; при выключенном тумблере «Скрывать в трей при закрытии» крестик закрывает приложение. «Выйти» в меню трея ставит `quitting` и завершает процесс.
- Флаг `--autostart` (запись автозапуска в `HKCU\...\Run`) запускает окно сразу скрытым в трей. Тумблер «Скрывать в трей при закрытии» (default true, «Настройки → Запуск») хранится в `ui-prefs.json` (`minimize_to_tray`) и localStorage (`wbs-mail-minimize-to-tray`), синхронизируется командой `set_tray_behavior(enabled)`.
- На Android трея нет: `set_tray_behavior`/`set_glass_tint` — no-op (non-Windows), окно закрывается системно, как раньше.

### Внешние ссылки

`validate_external_url` / `open_external_link` (Rust) и `MainActivity.openUrl` (Kotlin) открывают в системном браузере любые `http(s)`-ссылки с непустым хостом: ссылки из писем, страницы GitHub/WBS и официальные страницы паролей приложений. Остальные схемы (`file:`, `javascript:`, `ms-msdt:`, `data:`, `intent:`, `content:` и т. п.) отклоняются; Rust дополнительно проверяет длину ≤ 4096 и отсутствие управляющих символов/пробелов. В Rust-команде `open_external_link` и в Android-мосте `WBSAndroid.openUrl` используется одна и та же проверка. Ссылки из писем автоматически не открываются — только по клику пользователя; HTML-письма показываются в sandbox-iframe, и клик по ссылке передаётся в `onExternalLink` → `openExternalUrl`.

## Автообновление (Windows)

- Плагин `tauri-plugin-updater` подключается только под `#[cfg(windows)]`; в `tauri.conf.json` включён `createUpdaterArtifacts`, прописан публичный ключ и endpoint `https://github.com/woparh/wbs-mail/releases/latest/download/latest.json`.
- Команда `check_for_update` возвращает `{ available, version, notes, date }`. Скачивание и установка разделены: `download_update` скачивает подписанный установщик, проверяет подпись и отдаёт прогресс через `mail:update-progress` (`downloading` → `verifying`), а `install_downloaded_update` повторно проверяет версию и ставит его через фирменный мастер в тихом режиме (`/P` + `/UPDATE` → встроенный NSIS запускается с `/S`).
- В интерфейсе: тихая проверка при запуске (~2,6 с), ручная проверка в «О программе» и в окне «Что нового». Полоса `.upd-strip` над почтой показывается только при `updateInfo?.available` и без обновления не занимает место. Окно `UpdateDialogs` повторяет поток WBS Kit: `downloading → verifying → ready → installing | error`, затем перезапуск приложения.
- После запуска новой версии `App.tsx` сравнивает `wbs-mail-last-run-version` с версией из bootstrap и один раз показывает `AfterUpdateDialog`.
- Настройки интерфейса (тема, акцент, логотип, принятые документы, снег, параметры WBSGlass, уведомления и поведение трея) хранятся в `ui-prefs.json` рядом с базой писем (`load_ui_prefs`/`save_ui_prefs`, атомарная запись) и зеркалируются в localStorage. `UiPrefs.wbsglass` и legacy-поле `hyperglass` (`#[serde(skip_serializing)]`) в Rust — сырой JSON (`Option<serde_json::Value>`): `UiPrefs::migrated()` переносит старый `hyperglass` в `wbsglass`, фронт нормализует значения (`src/wbsglass.ts`), поэтому повреждённое значение не сбрасывает остальные настройки; старые ключи `wbs-mail-hyperglass` мигрируют в `wbs-mail-wbsglass`. Оболочка повторяет WBS Kit: `.app-bg.hub-root` + снег (включён по умолчанию, тумблер в «Оформлении») + `TitleBar` + плавающий `.rail.glass` + `.content` с полноэкранными «Что нового», «Настройки» и «О программе» (`HubChrome.tsx`, `About.tsx`, `styles/hub.css`). WBSGlass — слой стекла `.glass` по формулам WBS Kit v2 (`src/styles/wbsglass.css`, карточка `components/WbsGlassSettings.tsx`), выключен по умолчанию; при включении `set_glass_tint(theme, true)` снимает нативный Acrylic/Mica (`clear_acrylic`/`clear_mica`), чтобы за панелями был виден рабочий стол, при выключении возвращает нативный фон по теме. Логотип `LogoMark` (`icons.tsx`, `styles/brand-logo.css`) — сборный анимированный конверт WBS (цикл 4.8 с, `prefers-reduced-motion` → статичный знак), используется в шапке, рейле, «О программе», согласии, приветствии и превью настроек; выбранный логотип также становится иконкой окна/трея/тоста (`set_app_logo`, `src/appIcon.ts`). Логотипы почтовых сервисов вместо буквенных аватаров — `components/ProviderLogo.tsx`.
- Приватный ключ подписи (`TAURI_SIGNING_PRIVATE_KEY`) хранится вне репозитория; в репозитории только публичный ключ.
- Формат `latest.json`: `version`, `notes`, `pub_date`, `platforms["windows-x86_64"] = { signature, url }`. Установщик в релизе называется `WBS-Mail-<версия>-x64-setup.exe`, рядом лежит `.sig`.

## Автообновление (Android, с 0.1.7)

- Манифест — `android.json` в релизе: `{ version, notes?, date?, url, size?, sha256 }`, адрес `https://github.com/woparh/wbs-mail/releases/latest/download/android.json` (переопределяется на этапе сборки переменной `WBS_MAIL_ANDROID_MANIFEST_URL` — для локального стенда разрешены только `http://10.0.2.2:`, `http://127.0.0.1:` и `http://localhost:`). Команды те же, что и на Windows (`check_for_update`, `download_update`, `install_downloaded_update` в `lib.rs`); под `target_os = "android"` они вызывают помощники модуля `android_update.rs` (`manifest_url`, `validate_apk_url`, `valid_sha256`, `install_apk` и др.) вместо `tauri-plugin-updater`.
- Скачивается один универсальный APK в `app_cache_dir()/updates/wbs-mail-<версия>.apk`; прогресс отдаётся общим событием `mail:update-progress` не чаще раза в 200 мс (его слушает `App.tsx` и на Windows, и на Android). Ссылка на APK допускается только с `https://github.com/woparh/wbs-mail/releases/download/` (и тестового локального стенда), SHA-256 сверяется с манифестом до установки, версия должна быть строго новее установленной.
- Установка: `ApkUpdateBridge.install(context, path)` через JNI открывает системный установщик через `FileProvider` (`REQUEST_INSTALL_PACKAGES`). Если разрешение «Установка неизвестных приложений» для WBS Mail не выдано, открывается экран настроек `ACTION_MANAGE_UNKNOWN_APP_SOURCES`; после возврата `MainActivity.onResume` вызывает `ApkUpdateBridge.resumePending`. Android в любом случае показывает системное подтверждение установки.
- В release-сборке R8 переименовывает классы и методы Kotlin-моста, поэтому в `gen/android/app/proguard-rules.pro` закреплено `-keep class ru.wopblockstudio.mail.ApkUpdateBridge { public static <methods>; }` (без этого вызов JNI падал с `Java exception was thrown`). При `JavaException` модуль вызывает `env.exception_describe()` перед очисткой.
- Там же закреплено `-keep class ru.wopblockstudio.mail.SecretStoreBridge { public static <methods>; }`: `setSecret`/`getSecret`/`deleteSecret` вызываются из Rust через JNI по точным именам, и без keep R8 в 0.1.7/0.1.8 их переименовывал — сохранение пароля падало с `Java exception was thrown`. Правило добавлено в 0.1.9.
- В интерфейсе: проверка при запуске (как на Windows) и вручную в «О программе»; окно `UpdateDialogs` показывает скачивание APK, проверку суммы и кнопку «Установить». На Android нативного плагина `tauri-plugin-updater` нет — он подключён только под `#[cfg(windows)]`.

## Android

- Оболочка Tauri Android + `MainActivity.kt`: системные панели, уведомления, выбор файлов, открытие разрешённых ссылок, аппаратная кнопка «Назад».
- На Android работает тот же реальный движок, что и на Windows (`wbs-mail.sqlite3` в приватной папке приложения): подключение по паролю приложения, IMAP/SMTP, синхронизация, чтение, поиск и отправка.
- Секреты хранит `AndroidSecretStore` (`apps/desktop/src-tauri/src/android_secrets.rs`) — реализация `SecretStore` поверх JNI-моста `SecretStoreBridge.kt` (`gen/android/app/src/main/java/ru/wopblockstudio/mail/`). Ключ AES-256-GCM создаётся в AndroidKeyStore и не экспортируется; в приватных SharedPreferences `wbs_mail_secrets` пишется только `Base64(IV):Base64(шифртекст)`. Класс моста загружается через `Context.getClassLoader()` и кэшируется глобальной ссылкой JNI, `ndk-context` даёт `JavaVM` и `Context` на рабочих потоках Tauri.
- Вход через браузер (OAuth) на Android пока не поддерживается: `list_provider_presets` принудительно отдаёт `oauth_ready = false`, мастер скрывает вкладку OAuth; Outlook без OAuth показывает понятное пояснение. Кнопки официальных страниц паролей приложений и ссылки из писем работают и на Android через `WBSAndroid.openUrl` (любые `http(s)`-ссылки, остальные схемы отклоняются).
- Массовые действия и корзина: в `MessageList.tsx` режим выбора («Выбрать» → чекбоксы `.msg-check` → «Выбрать все (N)» / «Снять все») и панель `.bulk-bar` с действиями «Прочитано», «Непрочитано», «В архив», «В корзину», а в корзине — «Удалить навсегда». `App.bulkAction` выполняет выбранное через `api.setSeen/archive/trash/deleteForever` для каждого письма и обновляет список. В `Rail` добавлены разделы «Архив» и «Корзина». На Windows и Android; шапка GitHub (`StarBanner`) удалена, на телефоне плашка «Все ящики» вынесена над поиском.
- На Android почта обновляется сама: при запуске, при возвращении в приложение и раз в минуту, пока оно открыто (на Windows — раз в 3 минуты); в нижней панели `Rail` есть кнопка синхронизации.
- Секреты не попадают в SQLite и журналы; при удалении ящика `Engine::remove_account` стирает запись из хранилища через тот же мост.
- Интерфейс на Android — непрозрачный фон-аврора; эффекты жидкого стекла включаются только для `html[data-platform="windows"]`. Трея и тумблера трея нет, `set_tray_behavior`/`set_glass_tint` — no-op, окно закрывается системно, как раньше.
- Производительность Android (0.1.7): `html[data-platform="android"]` отключает `backdrop-filter` у всех элементов (панели получают плотную заливку `--glass` 0.86/0.94 в тёмной и светлой темах), бесконечную анимацию `aurora-drift` у `.app-bg::after` и блик `sheen`; остаются только снег и точка на панели. Снег (`.snow-layer i`) анимируется через `transform: translate3d(0, var(--snow-size), 0)` на композиторе: слой на тайл выше (`top: calc(-1 * var(--snow-size))`) и сдвигается ровно на высоту повторяющегося фона за цикл (260/420/560 px). На Windows анимация фона и стекло остаются прежними, снег тоже использует transform. Внимание: минификатор Vite/Lightning CSS при указании пары `-webkit-backdrop-filter` + `backdrop-filter` с `!important` может оставить только префиксный вариант; в исходнике задаётся только стандартное `backdrop-filter: none !important`, а префикс минификатор добавляет сам.

## Безопасность интерфейса

- Строгий CSP в `tauri.conf.json`; HTML писем очищается по белому списку (`sanitize.ts`) и показывается в sandbox-iframe без скриптов. Внешние картинки загружаются командой `fetch_remote_image` (только `http(s)`, публичные адреса, проверка сигнатуры байт, лимиты размера и кэша); `cid:`-вложения подставляются как data URL. Диапазон `198.18.0.0/15` не блокируется: его используют VPN-клиенты с fake-IP DNS, и блокировка ломала загрузку картинок с CDN у таких пользователей. Из DNS-ответа выбирается первый публичный адрес (предпочтительно IPv4), частные адреса пропускаются по одному.
- Пароли, токены, ключи подписи и `.env` отсутствуют в репозитории; `.gitignore` исключает базы, ключи и артефакты сборки.

## Сборка и релиз

```powershell
# из корня
cargo test --workspace
cargo test --manifest-path apps\desktop\src-tauri\Cargo.toml --lib

# интерфейс и приложение
cd apps\desktop
npm install
npm run build
npm run tauri dev
npm run tauri build      # NSIS-основа → target\release\bundle\nsis

# фирменный мастер установки WPF вокруг NSIS и подпись внешнего exe
$env:TAURI_SIGNING_PRIVATE_KEY = '<путь к ключу или base64>'
node installer\build-installer.mjs --out ..\..\artifacts\WBS-Mail-0.1.9-x64-setup.exe

# Android (JDK 21, Android SDK/NDK); release-сборка, выравнивание под 16-килобайтные страницы памяти
$env:RUSTFLAGS = '-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384'
npm run tauri android build -- --apk --target aarch64 armv7 x86_64   # универсальный APK (arm64 + 32-бит ARM + x86_64)
npm run tauri android build -- --apk --target aarch64               # отдельный arm64
npm run tauri android build -- --apk --target x86_64                # только эмулятор
```

Текущая версия — **0.1.9** (Android: `-keep` для `SecretStoreBridge` в `proguard-rules.pro` — исправлено сохранение паролей и токенов в Android Keystore, из-за переименования методов R8 в release-сборках 0.1.7/0.1.8 подключение ящика падало с `Java exception was thrown`; в 0.1.8 вошли исправления после 0.1.7: читаемая кнопка «Удалить навсегда» в светлой теме, подпись «Цепочки» скрыта и заголовок списка не обрезается, guard на вложенной кнопке-звёздочке, `aria-multiselectable` и `aria-hidden` у списка, открытое письмо закрывается при массовых archive/trash из любой папки и тост считается по фактическим `deleted`/`trashed`; Android: release-сборка, снег через transform, без живого размытия и анимированного фона; Windows: стекло WBSGlass по формулам WBS Kit с отключением нативного Acrylic/Mica при включении, сборный анимированный логотип-конверт WBS, снег на фоне, письма с картинками на светлом листе, согласие с документами один раз, иконка приложения/трея/тоста следует выбранному логотипу, кнопка «Развернуть/Восстановить», трей с меню и настройками уведомлений/закрытия, автозапуск `--autostart` стартует свёрнутым в трей). В релизе `v0.1.9` — установщик Windows, `.sig`, `latest.json`, `android.json` и один универсальный Android APK 0.1.9 (`wbs-mail-0.1.9-universal.apk`, arm64-v8a + armeabi-v7a + x86_64; `versionCode` 1009); отдельные ABI-APK в релиз не выкладываются, APK 0.1.8 остаётся в релизе `v0.1.8`. Версия хранится в `Cargo.toml`, `apps/desktop/package.json`, `apps/desktop/src-tauri/Cargo.toml`, `tauri.conf.json` и `gen/android/app/tauri.properties` (последний генерируется Tauri CLI и в git не входит; `versionCode` = 1000 + patch).

Фон адаптивной иконки Android берётся из `gen/android/app/branding/ic_launcher_background.xml`: Tauri CLI при `android build` копирует его в `res/drawable/ic_launcher_background.xml` и перезаписывает ручные правки в `res/`. Менять фон нужно в `branding/` (в 0.1.6 — тёмно-фиолетовый с коралловым свечением под новый конверт WBS).

Публикуемые APK 0.1.9 — release-сборка Tauri (`app-universal-release-unsigned.apk` и варианты по ABI), как в 0.1.7/0.1.8: нативные библиотеки уже собраны с release-профилем и без отладочных символов, поэтому дополнительный `llvm-strip` не нужен (в 0.1.6 APK были debug-сборкой, и символы убирали через `llvm-strip --strip-debug` из NDK 27). Готовый APK выравнивается под 16 КБ и подписывается тем же `debug.keystore`, что и раньше:

```powershell
zipalign -f -P 16 4 app-release-unsigned.apk app-aligned.apk
apksigner sign --ks %USERPROFILE%\.android\debug.keystore --ks-key-alias androiddebugkey `
  --ks-pass pass:android --key-pass pass:android --out app-final.apk app-aligned.apk
zipalign -c -P 16 4 app-final.apk
```

Так `libwbs_mail_desktop_lib.so` остаётся выровненной под 16 КБ (`LOAD ... Align 0x4000`), а APK сохраняет ту же подпись (SHA-256 сертификата `fe459797…e345a`) и схемы подписи v2/v3; release-сборка ставится поверх 0.1.6/0.1.7/0.1.8.
