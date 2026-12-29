<p align="center">
  <img src="docs/icon.png" width="96" alt="WBS Mail">
</p>

<h1 align="center">WBS Mail</h1>

<p align="center">
  <b>All your mailboxes — in one calm window.</b><br>
  One feed, search, threads, attachments and notifications — on Windows and Android.<br>
  <sub>A <a href="https://wopblockstudio.ru">WopBlockStudio</a> (WBS) product · version 0.2.4</sub>
</p>

<p align="center">
  <a href="README.md">Русский</a> · <b>English</b>
</p>

<p align="center">
  <a href="https://github.com/woparh/wbs-mail/releases/latest"><img alt="Download WBS Mail" src="https://img.shields.io/badge/download-WBS%20Mail-7655c6?style=for-the-badge&logo=windows&logoColor=white"></a>
  <a href="#installation"><img alt="Android APK" src="https://img.shields.io/badge/Android-APK%208%2B-22d3ee?style=for-the-badge&logo=android&logoColor=0a0e1e"></a>
  <a href="#license"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-b29aff?style=for-the-badge&logo=opensourceinitiative&logoColor=0a0e1e"></a>
</p>

<p align="center">
  <img src="docs/hero.webp" alt="WBS Mail: mail feed with provider logos, appearance settings and what's new" width="100%">
</p>

## Screenshots

| **Feed and reading** — mail from different accounts with provider logos | **Connect mail** — the wizard with Gmail, Yandex Mail, VK Mail, Outlook, iCloud and Yahoo logos |
|:---:|:---:|
| ![Feed and reading](docs/screens/01-mail-overview.webp) | ![Connect mail](docs/screens/02-connect-mail.webp) |

| **Settings and appearance** — theme, seven accents and six logo variants | **What's new** — releases in plain language, no technical jargon |
|:---:|:---:|
| ![Settings and appearance](docs/screens/03-settings.webp) | ![What's new](docs/screens/04-whats-new.webp) |

| **About** — version, components and updates | **Light theme** — the same feed and reading view |
|:---:|:---:|
| ![About](docs/screens/05-about.webp) | ![Light theme](docs/screens/06-light-theme.webp) |

## What it does

### One feed for every mailbox

Gmail, Yandex Mail, VK Mail / Mail.ru, Outlook / Microsoft 365, iCloud Mail, Yahoo Mail and your own IMAP/SMTP server — in a single feed with search and threads.

- **App-password sign-in** — the login is checked before saving, so a wrong password never reaches the database. On Windows, browser sign-in is available for providers with OAuth configured.
- **Connect wizard** — Gmail, Yandex Mail, VK Mail / Mail.ru, iCloud and Yahoo have a button that opens the provider's official page for creating an app password, plus a short hint about what to choose. Passwords can be pasted as they are: spaces and invisible characters are stripped, Apple password dashes are kept, while on a custom IMAP/SMTP server spaces inside a password stay as typed.
- **Clear sign-in errors** — for Yandex, Mail.ru/VK, iCloud, Yahoo and custom servers the hint explains exactly what to fix. Outlook and Microsoft 365 require browser sign-in and are not available yet without a configured OAuth client.
- **Folders and filters** — All / Unread / Flagged, archive, junk, trash, threads and search across the local cache.
- **Know which mailbox a letter belongs to** — every row in the list shows the account address, so two Yandex or Gmail accounts are never mixed up. On Windows the top strip is now a compact button for the current mailbox with a dropdown of all accounts: colour, service, full address and unread count, plus "All mailboxes".
- **Secrets never in the mail database** — passwords and tokens live in Windows Credential Manager, and on Android in the Android Keystore (an AES-256-GCM key never leaves the device). Removing an account wipes them together with its local cache.

### Reading and order

A letter opens to the right of the list; unread mail is marked as read automatically.

- **Safe HTML** — letters are sanitised and shown in a sandboxed frame without scripts; external images are not loaded.
- **Message actions** — flag, read/unread, archive, junk, trash and permanent delete from the letter or the list.
- **Attachments** — shown in the letter and saved in one click.

### Translating letters

The "Translate letter" button in an open letter translates the subject and body into Russian.

- **No key needed** — the free Google Translate endpoint is used by default (with MyMemory as a fallback). Before the first request WBS Mail warns that the subject and body go to an external translation service; the warning can be turned off with "Don't warn again".
- **Your own service and key** — "Settings → Mail → Translate letters": Google Translate (free), Google Cloud Translation, Yandex Cloud Translate (needs a key and a `folder_id`) or DeepL. The key lives in Windows Credential Manager, on Android in the Android Keystore; it never reaches settings, mail or logs. DeepL may need a VPN from Russia.
- **Auto-translate** — the "Translate letters automatically" switch (off by default): an open letter in another language is translated on its own, just like pressing the button.
- **How it looks** — above the letter there is a bar "Translated · language → Russian · service" and an "Original / Translation" toggle. An HTML letter is shown as text in translation (layout and images stay in the original), and letters already in Russian are not translated. The translation lives in memory for the session and does not change the letter in the database.

### Writing and attachments

New letters and replies let you pick the sending account.

- **Message rendering** — HTML mail is shown on a light sheet with dark text in either app theme; inline and remote images load (even with a VPN on), and the author's styling, backgrounds and image attachments are kept.
- **Links in letters** — open in the system browser on both Windows and Android. Only `http(s)` URLs are allowed; other schemes are rejected.
- **Bulk actions and Trash** — press "Select" in the message list, tick messages (or "Select all") and choose "Read", "Unread", "Archive" or "Trash"; from Trash letters can be deleted forever. "Archive" and "Trash" folders are in the left menu.
- **Recipients** — several addresses, copy, subject and body.
- **Attachments** — up to 25 MB per file and 50 MB total; on Windows you can drag files straight from Explorer into the window.
- **Outbox queue** — if the server is offline, the message waits in Outbox and is sent automatically when the connection returns.
- **Sent** — a sent letter is saved to your account's Sent folder.

### Notifications and startup

- **Windows** — a native notification for new mail with sender, subject and preview; click opens the letter in WBS Mail. Notifications can be turned off with the "Show notifications for new mail" switch.
- **Tray** — the close button hides the window to the tray (the "Hide to tray on close" switch is on by default); the tray menu has "Open WBS Mail" and "Quit", a left click opens the window, and the tray icon follows the chosen logo. With the switch off, the close button quits the app.
- **Android** — mail refreshes on its own: at launch, when the app returns to the foreground and once a minute while it is open; a sync button sits in the bottom bar. No tray; closing works as before.
- **Startup** — in "Settings → Startup" you can enable launch at Windows sign-in; autostart opens minimised to the tray.

### Looks

The shell and the full-page What's new, Settings and About screens follow the WBS Kit style.

- **Themes** — dark and light; on Windows real background blur (liquid glass) with soft edges, plus the WBS Kit-style **WBSGlass** mode: a "WBSGlass" switch and five controls (frost, tint, refraction, saturation and surface fill). With glass on, the window becomes transparent and the desktop shows through; off by default.
- **Snow background** — on by default, can be turned off in Settings → Looks.
- **Accents** — seven palettes: **Coral** (default), Amethyst, Ice, Pistachio, Amber, Fuchsia and Steel.
- **Logo** — a wide envelope with WBS letters and a violet S; six variants are available in Settings: Coral, Ink, White, Blue, Space and Amethyst. The logo assembles with an animation (strokes, tile, letters and a sheen) everywhere it is shown; it stays static when the system reduces motion. The chosen logo also becomes the window, tray and notification icon.
- **Provider logos** — Gmail, Yandex Mail, VK Mail, Outlook, iCloud, Yahoo and WBS Mail for custom IMAP/SMTP accounts — in account cards and the connect wizard.
- **Sender avatars** — the message list and the open letter show a sender avatar: Gmail, Yandex, Mail.ru/VK, iCloud, Outlook and Yahoo get their logos by sender domain; Ozon, Wildberries, Sber, T-Bank, Gosuslugi, Avito, Telegram, GitHub, YouTube, Twitch, Discord and other well-known services get their brand colour and monogram; everyone else gets coloured initials. Everything is computed on the device, with no network.
- **Settings stick** — theme, accent, logo, snow, WBSGlass, notifications, tray behaviour and accepted documents survive a restart. Settings are searchable, and the typeface is the WBS ANS-Regular.

### Updates

- **Windows** — WBS Mail checks [GitHub Releases](https://github.com/woparh/wbs-mail/releases/latest) itself, shows the changes, downloads the signed installer, verifies its signature and updates in place. Mailboxes, mail and settings stay where they are.
- **Android** — since 0.1.7 WBS Mail checks for updates itself, downloads one universal APK, verifies its checksum and opens the system installer. Android asks once to allow installs from WBS Mail. Since 0.2.1 updates can be installed from a patch: only the changes are downloaded instead of the whole APK, with a silent fallback to the full APK. 0.1.9 does not know the `patch` field yet and downloads the full 0.2.1 APK; later updates (0.2.1 → …) will arrive as a patch. Old APKs and temporary update files are removed from the cache.
- **No extra clutter** — the strip above the mail appears only when a new version is actually available. The update window shows downloading, signature verification and installation.
- **After an update** — a one-time dialog shows the highlights of the new version.
- **Manually** — "Settings → About" or the button in the What's new window. More in [docs/UPDATES.md](docs/UPDATES.md).

### Privacy and security

- **No ads, no tracking** — no analytics, telemetry or advertising. Mail travels only between your device and your mail server.
- **Protected connection** — mail servers are reached over TLS/STARTTLS only; on Android, passwords are additionally encrypted with an Android Keystore key.
- **Signed updates** — the digital signature is verified before installation.
- **Documents in plain sight** — the privacy policy, user agreement, licence and third-party notices can be read in the app and live in the repository: [PRIVACY.md](PRIVACY.md), [TERMS.md](TERMS.md), [LICENSE](LICENSE), [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
- **First-run consent** — on first launch WBS Mail shows a WBS Kit-style panel once: short notes on privacy and licence, the full terms and an "Accept and continue" button.

## Installation

Ready builds are on the [Releases](https://github.com/woparh/wbs-mail/releases/latest) page:

| file | what it is |
|---|---|
| `WBS-Mail-0.2.4-x64-setup.exe` | Windows 10/11 x64: WBS-style setup wizard — install folder, desktop and Start menu shortcuts, licence, progress; uninstall via Apps |
| `wbs-mail-0.2.4-universal.apk` | Android 0.2.4 release build — **one APK for all phones and tablets**: arm64-v8a + armeabi-v7a (32-bit ARM) + x86_64; about 28 MB instead of ~60 MB in 0.1.9 |
| `wbs-mail-0.2.4-from-0.2.3.patch` | delta-update patch for Android (0.2.3 → 0.2.4), downloaded by the app instead of the full APK |
| `latest.json`, `*.sig` | Windows auto-update files downloaded by the app itself |
| `android.json` | Android auto-update manifest (version, SHA-256, patch), downloaded by the app itself |

The 0.2.4 build lives in the [v0.2.4 release](https://github.com/woparh/wbs-mail/releases/tag/v0.2.4) — WBSGlass is transparent again: the window is built by the same Tauri rules as in 0.2.2, so the glass blurs the desktop behind it again, with no dark panels and no coloured lines along the edges (in 0.2.3 the window was created by hand and lost transparency). It also includes 0.2.3: quieter in the tray — after closing the window to the tray and when started with Windows, WBS Mail no longer keeps WebView2 alive; only one light process remains, checking mail in the background every minute and showing native Windows notifications, and the window is recreated by clicking the tray icon or a notification (theme, glass and logo are restored). It also includes 0.2.2: the compact bottom dock on phones and in narrow windows, a scrollable "Update installed" window and service icons in the mailbox menu; plus 0.2.1: letter translation, mailbox labels, sender avatars, delta updates by patch, an APK of ~28 MB and no non-working Android settings. The 0.1.9 APK remains in the [v0.1.9 release](https://github.com/woparh/wbs-mail/releases/tag/v0.1.9). The 0.2.4 APK is a release build signed with the same key: it installs over 0.1.6–0.2.3 and keeps settings and accounts.

**Requirements:** Windows 10/11 x64 with WebView2 (already included in Windows 11) or Android 8+.

Android ships as one universal APK — `wbs-mail-0.2.4-universal.apk`: it contains arm64-v8a, 32-bit ARM and x86_64, so it fits any phone or tablet (Android 8+) and the emulator; there is no architecture to choose. The APK is aligned for 16 KB memory pages (Android 15/16). Starting with 0.2.1 the app can install updates from a patch (`patch` in `android.json`): the 0.2.3 → 0.2.4 update arrives as a patch, while 0.2.2 and older download the full APK.

On first launch accept the terms (licence, privacy policy and user agreement) once — updates no longer ask again — then choose a mail provider, enter your address and an app password — WBS Mail verifies the login and shows your mail in one feed. For Yandex, enable IMAP and note that a new app password starts working in 2–3 hours; for Mail.ru/VK, link a phone and create an external-app password with full mail access; Outlook and Microsoft 365 require browser sign-in and are not available yet without a configured OAuth client. On Android the official-page button works too, while browser sign-in is not supported on phones yet.

## Building from source

You need Rust 1.98+, Node.js 26+ and npm; for Android also JDK 21 and the Android SDK/NDK. WebView2 is also required on Windows. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) (in Russian) for details.

```powershell
cd apps\desktop
npm install
npm run tauri dev        # run the window with hot reload
npm run tauri build -- --bundles nsis   # NSIS payload → src-tauri\target\release\bundle\nsis
node installer\build-installer.mjs --out ..\..\artifacts\WBS-Mail-0.2.4-x64-setup.exe
```

The WBS Kit-style Windows setup wizard (WPF) wraps the NSIS payload: `apps/desktop/installer/build-installer.mjs` compiles the shell, appends the NSIS payload and, when `TAURI_SIGNING_PRIVATE_KEY` is set (key path or base64), signs the outer exe. The signature in `latest.json` must belong to this outer wizard.

Engine tests: `cargo test --workspace` in the repository root.

## What's in the repository

> [!NOTE]
> **Here live the source code and documents.** WBS Mail is an open project: the engine, the app and the setup wizard are in this repository. Ready builds, the installer and APKs are on [Releases](https://github.com/woparh/wbs-mail/releases/latest).

- [apps/desktop](apps/desktop) — the WBS Mail app: Rust/Tauri shell and React interface
- [crates](crates) — the engine: mail and mailbox model, local SQLite store, IMAP/SMTP/MIME, sync and a developer CLI
- [apps/desktop/installer](apps/desktop/installer) — the WBS-style Windows setup wizard: WPF shell built around NSIS
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/DESIGN.md](docs/DESIGN.md) — how the engine and the look are built (in Russian)
- [CHANGELOG.md](CHANGELOG.md) — what changed from version to version (in Russian)
- [docs/UPDATES.md](docs/UPDATES.md) — how auto-update works and how a version is released (in Russian)
- [docs/screens](docs/screens) — app screenshots
- [PRIVACY.md](PRIVACY.md), [TERMS.md](TERMS.md), [LICENSE](LICENSE), [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) — app documents
- [SECURITY.md](SECURITY.md) — how to report a vulnerability

## Updates and releases

Ready builds and the list of changes are on the [Releases](https://github.com/woparh/wbs-mail/releases/latest) page; version history is in [CHANGELOG.md](CHANGELOG.md). How auto-update works and how a version is released is described in [docs/UPDATES.md](docs/UPDATES.md).

## Status and feedback

WBS Mail is an early public release: the main mail scenarios are ready, but small rough edges are still possible. If something goes wrong, please tell us — we read everything.

- **Found a bug or have a suggestion** — [GitHub Issues](https://github.com/woparh/wbs-mail/issues) (best with your version from "About" and what you were doing)
- **Telegram** — [@woparh_official](https://t.me/woparh_official)
- **Channel chat** — [@wopblockstudio_chat](https://t.me/wopblockstudio_chat)
- **YouTube** — [@woparh](https://www.youtube.com/@woparh)

> [!TIP]
> What helps in a report: what you clicked, what you expected, what actually happened, the app and Windows/Android version, a screenshot or a short video. Please never attach passwords, sign-in codes or private letters.

## License

The code is distributed under the [MIT License](LICENSE). The **WBS Mail** name, the envelope logo, icons and the **ANS-Regular** font are WopBlockStudio brand assets and are not covered by the MIT License — see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

<p align="center">
  <sub>© 2026 WopBlockStudio (WBS) · <a href="https://wopblockstudio.ru">wopblockstudio.ru</a></sub>
</p>
