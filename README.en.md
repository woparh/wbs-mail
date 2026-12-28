# WBS Mail

[Русский](README.md) · **English**

**All your mailboxes in one window.** Gmail, Yandex Mail, VK Mail, Outlook, iCloud, Yahoo and your own IMAP/SMTP server — in a single feed with search, conversations, attachments and notifications. Calm dark glass in the WBS colours, plus a light theme when you prefer it brighter.

A [WopBlockStudio](https://wopblockstudio.ru) (WBS) product · version **0.1.3** · Windows 10/11 x64 · Android 8+ · open source

[![Download for Windows](https://img.shields.io/badge/download-Windows-7655c6?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/woparh/wbs-mail/releases/latest)
[![Android APK](https://img.shields.io/badge/APK-Android-22d3ee?style=for-the-badge&logo=android&logoColor=0a0e1e)](https://github.com/woparh/wbs-mail/releases/latest)
[![MIT License](https://img.shields.io/badge/license-MIT-b29aff?style=for-the-badge&logo=opensourceinitiative&logoColor=0a0e1e)](LICENSE)
[![GitHub](https://img.shields.io/badge/GitHub-woparh%2Fwbs--mail-0a0e1e?style=for-the-badge&logo=github&logoColor=white)](https://github.com/woparh/wbs-mail)

> [!IMPORTANT]
> **WBS Mail is an early public release.** On Windows you can connect real mailboxes and use the app every day. On Android real mailboxes work too — Gmail, Yandex Mail, VK Mail, iCloud, Yahoo and your own server via an app password; browser OAuth sign-in is not supported on phones yet.
> The demo mode is gone: WBS Mail works only with your real mail.

---

## Screenshots

| | |
|-|-|
| **First launch** — WBS Kit-style consent to the terms | **What's new** — human-readable changes |
| ![First launch](docs/screens/08-acceptance.webp) | ![What's new](docs/screens/02-whats-new.webp) |
| **Welcome screen** — after accepting the terms | **Setup wizard** — folder, shortcuts and license |
| ![Welcome screen](docs/screens/01-welcome.webp) | ![Setup wizard](docs/screens/09-setup.webp) |
| **Installation** — WBS Kit-style progress | **Done** — launch WBS Mail right away |
| ![Installation](docs/screens/10-setup-progress.webp) | ![Done](docs/screens/11-setup-done.webp) |
| **After an update** — highlights of the new version | **About** — version, updates and documents |
| ![After an update](docs/screens/03-update.webp) | ![About](docs/screens/04-about.webp) |
| **Privacy policy** — read right inside the app | **Connect mail** — Gmail, Yandex, VK Mail, Outlook or your own server |
| ![Privacy policy](docs/screens/05-privacy.webp) | ![Connect mail](docs/screens/06-connect.webp) |
| **Light theme** — the same window in milky glass | |
| ![Light theme](docs/screens/07-light.webp) | |

---

## What it does

- **One feed for every mailbox:** Gmail, Yandex Mail, VK Mail / Mail.ru, Outlook / Microsoft 365, iCloud Mail, Yahoo Mail and a custom IMAP/SMTP server.
- **Careful sign-in:** app passwords are checked before saving; on Windows OAuth browser sign-in is available for providers where it is configured, while Android uses app passwords for now. Passwords and tokens live in Windows Credential Manager, and on Android in the **Android Keystore** (an AES-256-GCM key never leaves the device; only the encrypted blob is kept in app preferences), never in the mail database.
- **Reading:** folders, conversations, All / Unread / Flagged filters, local search, clean HTML in a sandboxed frame without scripts, external images blocked, attachments saved in one click.
- **Writing:** new letters and replies, attachments up to 25 MB each and 50 MB total, drag-and-drop from Explorer on Windows. If the server is offline, the message waits in Outbox and is sent when the connection returns.
- **Notifications and startup:** native Windows notifications with sender, subject and preview; click opens the letter in WBS Mail. Optional launch at Windows sign-in. On Android mail refreshes on its own — at launch, when the app returns to the foreground and once a minute while it is open; a sync button sits in the bottom bar.
- **Looks:** dark and light themes, real Windows acrylic glass, seven accents (Amethyst by default, Coral, Ice, Pistachio, Amber, Fuchsia, Steel) and the WBS ANS-Regular typeface.
- **Updates:** on Windows the app checks GitHub Releases, shows the changes, downloads a signed installer and updates in place while keeping mailboxes, mail and settings. After an update it shows a one-time welcome dialog with the highlights.
- **Privacy:** no ads, analytics or telemetry. Mail travels only between your device and your mail server over TLS/STARTTLS; on Android secrets are additionally encrypted with an Android Keystore key. Signed updates are verified before installation.
- **Clear first-run consent:** on the first launch WBS Mail shows a WBS Kit-style panel once — four plain-language points on privacy and license, the full terms and an “Accept and continue” button.

Full documents: [PRIVACY.md](PRIVACY.md), [TERMS.md](TERMS.md), [LICENSE](LICENSE), [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md), [SECURITY.md](SECURITY.md). The in-app documents are in Russian, matching the interface.

---

## Installation

Ready builds are on the [Releases](https://github.com/woparh/wbs-mail/releases/latest) page:

| file | what it is |
|---|---|
| `WBS-Mail-0.1.3-x64-setup.exe` | Windows 10/11 x64 WBS-style setup wizard — choice of install folder, desktop and Start menu shortcuts, license, progress (uninstall via Apps) |
| `wbs-mail-0.1.3-universal-debug.apk` | Android phones and tablets: arm64-v8a + armeabi-v7a (32-bit ARM) + x86_64. Use this if you are not sure about your phone's architecture |
| `wbs-mail-0.1.3-arm64-v8a-debug.apk` | Android arm64 — most modern phones (smaller than the universal build) |
| `wbs-mail-0.1.3-x86_64-debug.apk` | Android emulator and x86_64 devices only — not for phones |
| `latest.json`, `*.sig` | Windows auto-update files downloaded by the app itself |

If Android says the app is incompatible with your phone, the APK architecture does not match: install `wbs-mail-0.1.3-universal-debug.apk` (all architectures: arm64, 32-bit ARM and x86_64) or `arm64-v8a` for a modern phone; the separate `x86_64` build is for the emulator only. The APKs are aligned for 16 KB memory pages (Android 15/16).

On first launch accept the terms (license, privacy policy and user agreement), then choose a mail provider, enter your address and an app password — WBS Mail verifies the login and shows your mail in one feed. Hints for Gmail, Yandex, VK Mail and Outlook are built into the setup wizard. For Gmail the wizard has an “Open Google app passwords” button, and the app password can be pasted exactly as Google shows it, spaces included: WBS Mail strips them automatically. On Android you need an app password (where the provider requires one, the regular account password will not work); browser sign-in is not supported on phones yet.

---

## Building from source

You need Rust 1.98+, Node.js 26+ and npm; for Android also JDK 21 and the Android SDK/NDK. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) (in Russian) for details.

```powershell
cd apps\desktop
npm install
npm run tauri dev        # run the window with hot reload
npm run tauri build      # NSIS payload → src-tauri\target\release\bundle\nsis
node installer\build-installer.mjs --out ..\..\artifacts\WBS-Mail-0.1.3-x64-setup.exe
```

The WBS Kit-style Windows setup wizard (WPF) wraps the NSIS payload: `apps/desktop/installer/build-installer.mjs` compiles the shell, appends the payload and, when `TAURI_SIGNING_PRIVATE_KEY` is set (key path or base64), signs the outer exe. The signature in `latest.json` must belong to this outer wizard.

Engine tests: `cargo test --workspace` in the repository root.

---

## Feedback

WBS Mail is an early public release. If something goes wrong, please tell us — we read everything.

- **Bugs and ideas:** [GitHub Issues](https://github.com/woparh/wbs-mail/issues)
- **Telegram:** [@woparh_official](https://t.me/woparh_official)
- **Discord:** [discord.gg/woparh](https://discord.gg/woparh)
- **VK:** [vk.com/woparh_official](https://vk.com/woparh_official)
- **YouTube:** [@woparh](https://www.youtube.com/@woparh)

Please never attach passwords, sign-in codes or private letters to a public report.

---

## License

The source code is available under the [MIT License](LICENSE). The **WBS Mail** name, the postmark logo, icons and the **ANS-Regular** font are WopBlockStudio brand assets and are not covered by the MIT License — see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

© 2026 WopBlockStudio (WBS) · https://wopblockstudio.ru
