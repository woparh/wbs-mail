# Сторонние компоненты WBS Mail

WBS Mail построен на открытых технологиях. Ниже перечислены основные компоненты и лицензии; полный список зависимостей с версиями находится в `Cargo.lock` и `package-lock.json` репозитория.

## Оболочка и интерфейс

- Tauri 2 (MIT / Apache-2.0) — оболочка настольного и мобильного приложения, включая официальный плагин автообновления tauri-plugin-updater (MIT / Apache-2.0).
- React 19 и React DOM (MIT) — интерфейс пользователя.
- Vite 8, TypeScript, @vitejs/plugin-react (MIT / Apache-2.0) — сборка интерфейса.
- Rust: tokio, serde, reqwest, rusqlite (SQLite public domain), async-imap, lettre, mail-parser, mail-builder, oauth2, keyring и другие крейты (в основном MIT / Apache-2.0).

## Платформы

- WebView2 (Microsoft) — отображение интерфейса на Windows.
- AndroidX, Kotlin, Gradle и компоненты Android SDK (Apache-2.0 / собственные лицензии Android Open Source Project).

## Шрифт и фирменные материалы

- ANS-Regular — фирменный шрифт WBS (WopBlockStudio / WBS Kit), используется в интерфейсе и уведомлениях; права на распространение вне продуктов WopBlockStudio не предоставляются.
- Логотип-штемпель WBS Mail, иконки и словесный знак — материалы WopBlockStudio; лицензия MIT на исходный код не даёт права выдавать переименованные сборки за официальный WBS Mail.
