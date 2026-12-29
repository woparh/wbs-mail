//! WBS Mail desktop shell: Tauri commands over the headless `wbs-mail-sync` engine.
//!
//! On Windows the app runs the persistent engine on IMAP/SMTP with passwords and OAuth tokens in
//! Windows Credential Manager; on Android the same engine stores them encrypted by Android
//! Keystore. A fresh install starts with no accounts and invites the user to connect a mailbox;
//! removing the last mailbox simply returns to that welcome screen. Other platforms without a
//! secret store show the platform note instead of fictional mail.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration as StdDuration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use wbs_mail_domain::{
    all_presets, preset_for, Account, AccountOverview, Address, AuthKind, ConnectionSecurity,
    InboxPage, MessageDetail, OutgoingAttachment, ProviderKind, ProviderPreset, SendDraft,
    SendReceipt, ServerConfig, UnifiedQuery,
};
#[cfg(windows)]
use wbs_mail_protocol::KeyringSecretStore;
#[cfg(any(test, not(any(windows, target_os = "android"))))]
use wbs_mail_protocol::MemorySecretStore;
use wbs_mail_protocol::{
    OAuthConfig, OAuthSession, Secret, SharedSecretStore, DEFAULT_LOOPBACK_PORT,
};
use wbs_mail_store::{OutboxItem, Store};
#[cfg(test)]
use wbs_mail_sync::MockBackend;
use wbs_mail_sync::{
    build_account, build_custom_account, ArrivalNotice, Engine, FlushOutboxReport, ImapBackend,
    SyncError, SyncReport,
};

/// Throwaway database used by builds before 0.1.1. It is removed on startup now that the app
/// works only with connected mailboxes.
const LEGACY_DEMO_DB_FILE: &str = "wbs-mail-demo.sqlite3";
const REAL_DB_FILE: &str = "wbs-mail.sqlite3";
const UI_PREFS_FILE: &str = "ui-prefs.json";

/// Durable UI state kept next to the mailbox database instead of only in the WebView profile.
/// This keeps accent, theme, logo choice and legal acceptance when the WebView cache is reset.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct UiPrefs {
    theme: Option<String>,
    accent: Option<String>,
    logo: Option<String>,
    legal_accepted: Option<String>,
    whats_new_seen: Option<String>,
    last_run_version: Option<String>,
    /// Falling snow on the hub background; absent in older profiles, which keeps it on.
    snow: Option<bool>,
    /// WBSGlass parameters (same shape as WBS Kit `ui.wbsglass`), kept as raw JSON so a damaged
    /// value is normalized on the web side instead of resetting every other preference.
    wbsglass: Option<serde_json::Value>,
    /// First HyperGlass build key: read once and migrated to `wbsglass`; never written back.
    #[serde(skip_serializing)]
    hyperglass: Option<serde_json::Value>,
    /// Hide the window to the system tray on close instead of quitting; absent keeps it on.
    minimize_to_tray: Option<bool>,
    /// Show system notifications about new mail; absent keeps them on.
    notifications: Option<bool>,
    /// Translation service: `google_free` (default), `google_cloud`, `yandex_cloud`, `deepl`.
    translate_provider: Option<String>,
    /// Translate letters automatically when opened; absent keeps it off.
    translate_auto: Option<bool>,
    /// Yandex Cloud folder id (not a secret) used by the `yandex_cloud` provider.
    translate_folder_id: Option<String>,
    /// The user chose not to see the third-party translation warning again.
    translate_warned: Option<bool>,
}

impl UiPrefs {
    fn wbsglass_value(&self) -> Option<&serde_json::Value> {
        self.wbsglass.as_ref().or(self.hyperglass.as_ref())
    }

    /// Copy with the legacy `hyperglass` key moved into `wbsglass`.
    fn migrated(&self) -> UiPrefs {
        UiPrefs {
            wbsglass: self.wbsglass_value().cloned(),
            hyperglass: None,
            ..self.clone()
        }
    }
}

fn read_ui_prefs(path: &Path) -> UiPrefs {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<UiPrefs>(&raw).ok())
        .unwrap_or_default()
}

fn write_ui_prefs(path: &Path, prefs: &UiPrefs) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(err_string)?;
    }
    let json = serde_json::to_vec_pretty(prefs).map_err(err_string)?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, json).map_err(err_string)?;
    std::fs::rename(&temp, path).map_err(err_string)
}
#[cfg(windows)]
const REAL_KEYRING_SERVICE: &str = "wbs-mail";
const OAUTH_CALLBACK_TIMEOUT: StdDuration = StdDuration::from_secs(300);
const REAL_SUPPORT_NOTE_NON_WINDOWS: &str = "Подключение почтовых ящиков пока доступно только в Windows: на Android системное хранилище секретов ещё не подключено. Следите за обновлениями в GitHub Releases.";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(target_os = "android")]
mod android_secrets;
#[cfg(target_os = "android")]
mod android_update;
mod translate;

/// Attachment limits shared by the native file reader (drag-and-drop) and the send command.
pub const MAX_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_TOTAL_ATTACHMENT_BYTES: usize = 50 * 1024 * 1024;
const MAX_ATTACHMENT_COUNT: usize = 20;

/// One pending or finished OAuth authorization attempt.
struct OAuthFlow {
    id: String,
    authorize_url: String,
    status: Arc<Mutex<OAuthFlowStatus>>,
    task: tauri::async_runtime::JoinHandle<()>,
}

/// Downloaded and signature-verified installer waiting for the user to confirm installation.
#[cfg(windows)]
struct PendingUpdate {
    version: String,
    bytes: Vec<u8>,
}

/// Downloaded and checksum-verified Android APK waiting for the user to confirm installation.
#[cfg(target_os = "android")]
struct PendingAndroidUpdate {
    path: PathBuf,
}

/// Shared application state managed by Tauri.
pub struct AppState {
    /// Persistent account engine. Present on Windows only: secrets live in Credential Manager.
    real_engine: Option<Arc<Engine>>,
    real_support_note: Option<String>,
    /// Translation API key (optional) in the platform secret store, same service as passwords.
    translate_secrets: SharedSecretStore,
    oauth: Mutex<Option<OAuthFlow>>,
    oauth_counter: AtomicUsize,
    /// Hide the main window to the tray when its close button is pressed.
    minimize_to_tray: AtomicBool,
    /// Set by «Выйти» in the tray menu so the close handler lets the app terminate.
    quitting: AtomicBool,
    /// Serializes manual and background synchronization so two passes never hit the same
    /// store and mailboxes at once.
    sync_lock: Arc<tokio::sync::Mutex<()>>,
    /// Mailbox message ids already considered for a new-mail toast (shared by manual and
    /// background passes so one letter never produces two notifications).
    notified_messages: Mutex<HashSet<i64>>,
    /// Toast taps waiting for the web view to finish loading its listener.
    pending_taps: Mutex<VecDeque<NotificationTapEvent>>,
    /// True after the main web view registered its listeners; reset when the window is recreated.
    main_ready: AtomicBool,
    #[cfg(windows)]
    pending_update: Mutex<Option<PendingUpdate>>,
    #[cfg(target_os = "android")]
    pending_apk: Mutex<Option<PendingAndroidUpdate>>,
}

impl AppState {
    fn lock_oauth(&self) -> MutexGuard<'_, Option<OAuthFlow>> {
        self.oauth
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The engine every data command talks to. With zero connected accounts the Windows engine
    /// simply returns empty results; on Android (no engine yet) commands report the platform note.
    fn active_engine(&self) -> Result<Arc<Engine>, String> {
        self.require_real_engine()
    }

    fn require_real_engine(&self) -> Result<Arc<Engine>, String> {
        self.real_engine.clone().ok_or_else(|| {
            self.real_support_note
                .clone()
                .unwrap_or_else(|| REAL_SUPPORT_NOTE_NON_WINDOWS.to_string())
        })
    }
}

#[derive(Debug, Serialize)]
pub struct Bootstrap {
    accounts: Vec<AccountOverview>,
    version: String,
    real_accounts_supported: bool,
    real_accounts_note: Option<String>,
}

fn build_bootstrap(state: &AppState) -> Result<Bootstrap, String> {
    let accounts = match &state.real_engine {
        Some(engine) => engine.list_accounts().map_err(err_string)?,
        None => Vec::new(),
    };
    Ok(Bootstrap {
        accounts,
        version: APP_VERSION.to_string(),
        real_accounts_supported: state.real_engine.is_some(),
        real_accounts_note: state.real_support_note.clone(),
    })
}

/// Provider preset as sent to the setup wizard. `oauth_ready` only exposes whether the client ID
/// environment variable is present; client secrets never leave the process.
#[derive(Debug, Serialize)]
struct ProviderPresetView {
    #[serde(flatten)]
    preset: ProviderPreset,
    color: String,
    oauth_ready: bool,
    oauth_env: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ConnectOutcome {
    account: Account,
    report: SyncReport,
    warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct OAuthFlowStatus {
    flow_id: String,
    state: String,
    email: String,
    provider: ProviderKind,
    redirect_uri: String,
    message: Option<String>,
    outcome: Option<ConnectOutcome>,
}

#[derive(Debug, Clone, Serialize)]
struct OAuthStart {
    flow_id: String,
    redirect_uri: String,
    browser_opened: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct CustomServerInput {
    imap_host: String,
    imap_port: u16,
    imap_security: ConnectionSecurity,
    smtp_host: String,
    smtp_port: u16,
    smtp_security: ConnectionSecurity,
}

/// Never derive `Debug` for a request carrying a password.
#[derive(Deserialize)]
struct ConnectPasswordRequest {
    provider: ProviderKind,
    email: String,
    #[serde(default)]
    display_name: String,
    password: String,
    #[serde(default)]
    custom: Option<CustomServerInput>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountSync {
    account_id: String,
    ok: bool,
    report: Option<SyncReport>,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct SyncErrorEvent {
    account_id: String,
    message: String,
}

/// Payload of a desktop system notification for one freshly arrived letter.
/// Mirrors the Android payload; fields the Windows toast does not show are simply ignored.
#[derive(Debug, Clone, Deserialize)]
struct IncomingToastPayload {
    message_id: i64,
    mailbox_id: String,
    sender: String,
    subject: String,
    snippet: String,
    mailbox: String,
    has_attachments: bool,
}

/// Emitted to the web view when the user clicks a Windows toast (body or its action button).
#[derive(Debug, Clone, Serialize)]
struct NotificationTapEvent {
    message_id: i64,
    mailbox_id: String,
}

#[cfg(windows)]
mod windows_toast {
    //! Real Windows toast notifications (Action Center) for the unpackaged debug desktop build.
    //!
    //! Tauri's notification plugin reports the generic PowerShell origin for apps that are not
    //! installed, so WBS Mail talks to WinRT directly and registers its own AppUserModelID under
    //! HKCU: the toast header then reads «WBS Mail» and the branded postmark icon is shown.

    use super::{
        err_string, queue_notification_tap, show_main_window, AppHandle, IncomingToastPayload,
        NotificationTapEvent,
    };
    use std::path::{Path, PathBuf};
    use std::time::Duration as StdDuration;
    use tauri_winrt_notification::{Duration as ToastDuration, IconCrop, Sound, Toast};
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    pub const TOAST_APP_ID: &str = "ru.wopblockstudio.mail";
    const TOAST_ICON_FILE: &str = "wbs-mail-toast.png";
    /// Default branded icon written to the toast file before the web view reports the selected logo.
    pub const DEFAULT_ICON_BYTES: &[u8] = include_bytes!("../icons/128x128@2x.png");

    /// Registers the WBS Mail AppUserModelID in HKCU and returns the toast icon file path.
    /// `Some(png)` writes the logo selected in Settings; `None` (app start, every notification)
    /// keeps the already saved logo and only seeds the default PNG when the file is missing or
    /// broken, so a chosen logo is never overwritten back to the default.
    /// Idempotent and per-user only (no administrator rights, no system-wide changes).
    pub fn ensure_identity(data_dir: &Path, png: Option<&[u8]>) -> Result<PathBuf, String> {
        let icon_path = data_dir.join(TOAST_ICON_FILE);
        match png {
            Some(bytes) => {
                let needs_write = std::fs::read(&icon_path)
                    .map(|current| current != bytes)
                    .unwrap_or(true);
                if needs_write {
                    std::fs::write(&icon_path, bytes).map_err(err_string)?;
                }
            }
            None => {
                let usable = std::fs::metadata(&icon_path)
                    .map(|meta| meta.len() >= 24)
                    .unwrap_or(false);
                if !usable {
                    std::fs::write(&icon_path, DEFAULT_ICON_BYTES).map_err(err_string)?;
                }
            }
        }
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey(format!(r"Software\Classes\AppUserModelId\{TOAST_APP_ID}"))
            .map_err(err_string)?;
        key.set_value("DisplayName", &"WBS Mail")
            .map_err(err_string)?;
        key.set_value("IconUri", &icon_path.to_string_lossy().into_owned())
            .map_err(err_string)?;
        Ok(icon_path)
    }

    fn toast_preview(payload: &IncomingToastPayload) -> String {
        let snippet = payload
            .snippet
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let mut preview = if snippet.is_empty() {
            if payload.has_attachments {
                "Письмо с вложением".to_string()
            } else {
                "Откройте письмо в WBS Mail".to_string()
            }
        } else {
            snippet
        };
        let limit = 165;
        if preview.chars().count() > limit {
            preview = preview.chars().take(limit - 1).collect::<String>();
            preview = format!("{}…", preview.trim_end());
        }
        let mailbox = payload.mailbox.trim();
        if mailbox.is_empty() {
            preview
        } else {
            format!("{mailbox} · {preview}")
        }
    }

    /// Shows one WBS Mail toast. The action argument is `open|<message_id>|<mailbox_id>`;
    /// clicking the toast body or its «Открыть письмо» button emits `mail:notification-tap`.
    pub fn show(
        app: &AppHandle,
        icon_path: &Path,
        payload: &IncomingToastPayload,
    ) -> Result<(), String> {
        let sender = payload.sender.trim();
        let sender = if sender.is_empty() {
            "Новый отправитель"
        } else {
            sender
        };
        let title = sender.to_string();
        let subject = payload.subject.trim();
        let subject = if subject.is_empty() {
            "Без темы".to_string()
        } else {
            subject.to_string()
        };
        let preview = toast_preview(payload);
        let launch = format!("open|{}|{}", payload.message_id, payload.mailbox_id);
        let activation_app = app.clone();
        let icon = icon_path.to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();

        std::thread::spawn(move || {
            let toast = Toast::new(TOAST_APP_ID)
                .title(&title)
                .text1(&subject)
                .text2(&preview)
                .icon(&icon, IconCrop::Square, "WBS Mail")
                .add_button("Открыть письмо", &launch)
                .launch(&launch)
                .duration(ToastDuration::Long)
                .sound(Some(Sound::Mail))
                .on_activated(move |action| {
                    if let Some(action) = action {
                        let mut parts = action.splitn(3, '|');
                        if matches!(parts.next(), Some("open")) {
                            if let (Some(id), Some(mailbox)) = (parts.next(), parts.next()) {
                                if let Ok(message_id) = id.parse::<i64>() {
                                    if message_id > 0 {
                                        let tap = NotificationTapEvent {
                                            message_id,
                                            mailbox_id: mailbox.to_string(),
                                        };
                                        // Toast activation arrives on a WinRT thread: create or
                                        // focus the window on the event-loop thread. When the
                                        // window was just created the tap is queued in AppState
                                        // and emitted once the fresh web view reports `main_ready`.
                                        let opener = activation_app.clone();
                                        if activation_app
                                            .run_on_main_thread(move || {
                                                show_main_window(&opener);
                                                queue_notification_tap(&opener, tap);
                                            })
                                            .is_err()
                                        {
                                            show_main_window(&activation_app);
                                            queue_notification_tap(
                                                &activation_app,
                                                NotificationTapEvent {
                                                    message_id,
                                                    mailbox_id: mailbox.to_string(),
                                                },
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Ok(())
                });
            let result = toast.show().map_err(err_string);
            let failed = result.is_err();
            let _ = tx.send(result);
            if !failed {
                // Keep the toast object (and its activation handler) alive while the notification
                // can still be clicked in Action Center. One lightweight sleeping thread per toast.
                std::thread::sleep(StdDuration::from_secs(30 * 60));
                drop(toast);
            }
        });

        rx.recv_timeout(StdDuration::from_secs(10))
            .map_err(|_| "Windows не ответил на показ уведомления".to_string())?
    }
}

/// Posts a real system notification about a newly arrived letter (Windows toast).
#[tauri::command]
fn notify_incoming_mail(app: AppHandle, payload: IncomingToastPayload) -> Result<(), String> {
    #[cfg(windows)]
    {
        let dir = app.path().app_data_dir().map_err(err_string)?;
        let icon = windows_toast::ensure_identity(&dir, None)?;
        windows_toast::show(&app, &icon, &payload)
    }
    #[cfg(not(windows))]
    {
        let _ = (&app, &payload);
        Err("системные уведомления рабочего стола пока поддерживаются только в Windows".into())
    }
}

/// Whether system notifications about new mail are enabled in `ui-prefs.json` (default on).
#[cfg(windows)]
fn notifications_enabled(app: &AppHandle) -> bool {
    app.path()
        .app_data_dir()
        .map(|dir| {
            read_ui_prefs(&dir.join(UI_PREFS_FILE))
                .migrated()
                .notifications
                .unwrap_or(true)
        })
        .unwrap_or(true)
}

/// Turns freshly arrived letters into toast payloads: one toast per message id ever seen, none
/// when notifications are switched off in Settings. Remembering ids even while notifications are
/// off keeps a whole backlog from popping up when they are enabled again.
#[cfg(any(windows, test))]
fn filter_new_arrivals(
    arrivals: &[ArrivalNotice],
    enabled: bool,
    seen: &mut HashSet<i64>,
) -> Vec<IncomingToastPayload> {
    let mut payloads = Vec::new();
    for notice in arrivals {
        if notice.message_id <= 0 || !seen.insert(notice.message_id) {
            continue;
        }
        if !enabled {
            continue;
        }
        let from_name = notice.from_name.trim();
        let from_email = notice.from_email.trim();
        let sender = if !from_name.is_empty() {
            from_name.to_string()
        } else if !from_email.is_empty() {
            from_email.to_string()
        } else {
            "Новый отправитель".to_string()
        };
        let account_name = notice.account_name.trim();
        let account_email = notice.account_email.trim();
        let mailbox = if !account_name.is_empty() {
            account_name.to_string()
        } else if !account_email.is_empty() {
            account_email.to_string()
        } else {
            "Почта".to_string()
        };
        let subject = notice.subject.trim();
        payloads.push(IncomingToastPayload {
            message_id: notice.message_id,
            mailbox_id: notice.mailbox_id.clone(),
            sender,
            subject: if subject.is_empty() {
                "Без темы".to_string()
            } else {
                subject.to_string()
            },
            snippet: notice.snippet.clone(),
            mailbox,
            has_attachments: notice.has_attachments,
        });
    }
    payloads
}

/// Single native notification path for every sync (background pass, manual `sync_all`, and
/// post-action `spawn_sync`): dedupes by message id in `AppState` and shows Windows toasts.
fn deliver_arrivals(app: &AppHandle, arrivals: &[ArrivalNotice]) {
    #[cfg(windows)]
    {
        if arrivals.is_empty() {
            return;
        }
        let enabled = notifications_enabled(app);
        let state = app.state::<AppState>();
        let payloads = {
            let mut seen = state
                .notified_messages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            filter_new_arrivals(arrivals, enabled, &mut seen)
        };
        if payloads.is_empty() {
            return;
        }
        let Ok(dir) = app.path().app_data_dir() else {
            return;
        };
        let Ok(icon) = windows_toast::ensure_identity(&dir, None) else {
            return;
        };
        for payload in payloads {
            if let Err(error) = windows_toast::show(app, &icon, &payload) {
                eprintln!("WBS Mail: не удалось показать уведомление: {error}");
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (app, arrivals);
}

/// Remembers a toast tap and emits it right away if the main web view is already listening.
#[cfg(windows)]
fn queue_notification_tap(app: &AppHandle, tap: NotificationTapEvent) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    {
        let mut pending = state
            .pending_taps
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if pending.len() < 16 {
            pending.push_back(tap);
        }
    }
    flush_pending_taps(app);
}

/// Emits queued toast taps once the main web view registered `mail:notification-tap`.
#[cfg(windows)]
fn flush_pending_taps(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    if !state.main_ready.load(Ordering::SeqCst) || app.get_webview_window("main").is_none() {
        return;
    }
    loop {
        let next = {
            let mut pending = state
                .pending_taps
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            pending.pop_front()
        };
        match next {
            Some(tap) => {
                let _ = app.emit("mail:notification-tap", tap);
            }
            None => break,
        }
    }
}

/// Called by the main web view after it subscribed to `mail:notification-tap` (and other
/// startup events); releases toast taps that were clicked while the window was being created.
#[tauri::command]
fn main_ready(app: AppHandle) {
    #[cfg(windows)]
    {
        if let Some(state) = app.try_state::<AppState>() {
            state.main_ready.store(true, Ordering::SeqCst);
        }
        flush_pending_taps(&app);
    }
    #[cfg(not(windows))]
    let _ = app;
}

fn err_string<E: std::fmt::Display>(error: E) -> String {
    error.to_string()
}

// ----- Inline and remote images of HTML messages -----
//
// Remote pictures are fetched by the native side (never directly from the web view) so that:
//  - requests carry no cookies/referrer and cannot be used to reach the local network (SSRF);
//  - only real raster images are returned, as `data:` URLs (the iframe keeps `img-src data:`);
//  - results are capped in count/size and cached in memory for the session.

const MAX_REMOTE_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_INLINE_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const MAX_INLINE_IMAGE_TOTAL: usize = 30 * 1024 * 1024;
const MAX_INLINE_IMAGES: usize = 40;
const MAX_IMAGE_REDIRECTS: usize = 4;
const REMOTE_IMAGE_TIMEOUT: StdDuration = StdDuration::from_secs(15);
/// Total decoded/data-URL budget of the in-memory picture cache, so a hostile letter cannot pin
/// hundreds of megabytes of images for the whole session.
const MAX_REMOTE_IMAGE_CACHE_BYTES: usize = 48 * 1024 * 1024;
const MAX_REMOTE_IMAGE_CACHE_ENTRIES: usize = 128;

#[derive(Default)]
struct RemoteImageCache {
    entries: HashMap<String, String>,
    bytes: usize,
}

static REMOTE_IMAGE_CACHE: OnceLock<Mutex<RemoteImageCache>> = OnceLock::new();

fn remote_image_cache() -> &'static Mutex<RemoteImageCache> {
    REMOTE_IMAGE_CACHE.get_or_init(|| Mutex::new(RemoteImageCache::default()))
}

/// Whitelisted raster image MIME types (SVG is deliberately excluded: inline SVG is active content).
fn image_mime_from_header(raw: &str) -> Option<&'static str> {
    let lower = raw
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match lower.as_str() {
        "image/png" => Some("image/png"),
        "image/jpeg" | "image/jpg" | "image/pjpeg" => Some("image/jpeg"),
        "image/gif" => Some("image/gif"),
        "image/webp" => Some("image/webp"),
        "image/bmp" | "image/x-ms-bmp" => Some("image/bmp"),
        "image/avif" => Some("image/avif"),
        _ => None,
    }
}

/// Detects the image type from magic bytes so a mislabeled server response cannot smuggle HTML/JS.
fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.len() >= 14 && &bytes[0..2] == b"BM" {
        Some("image/bmp")
    } else if bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && (&bytes[8..12] == b"avif" || &bytes[8..12] == b"avis")
    {
        Some("image/avif")
    } else {
        None
    }
}

fn normalize_inline_image_mime(header: &str, bytes: &[u8]) -> Option<&'static str> {
    sniff_image_mime(bytes).or_else(|| image_mime_from_header(header))
}

fn image_data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", BASE64.encode(bytes))
}

fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_documentation()
        || o[0] == 0 // 0.0.0.0/8 "this network"
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 carrier-grade NAT
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24 IETF protocol assignments
        // 198.18.0.0/15 (benchmarking) is deliberately NOT blocked: VPN clients with a TUN
        // interface and fake-IP DNS (sing-box, Clash, Amnezia, …) resolve every tunneled site,
        // including image CDNs, to 198.18.x.x. Blocking it made all letter images fail to load
        // for such users while the addresses still route only through the user's own tunnel.
        || o[0] >= 224 // multicast 224.0.0.0/4 and reserved 240.0.0.0/4
}

fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_blocked_ipv4(v4);
            }
            let seg = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00 // fc00::/7 unique local
                || (seg[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
                || (seg[0] == 0x2001 && seg[1] == 0x0db8) // 2001:db8::/32 documentation
                || (seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2] == 0) // 64:ff9b::/96 NAT64 (can embed private IPv4)
                || (seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2] == 1) // 64:ff9b:1::/48 local-use NAT64
                || (seg[0] == 0x2001 && seg[1] == 0x0000) // 2001::/32 Teredo (tunnels can target private hosts)
                || seg[0] == 0x2002 // 2002::/16 6to4 (embeds an IPv4 address)
                || v6.to_ipv4().is_some() // IPv4-compatible ::a.b.c.d
        }
    }
}

/// Accepts only http(s) image URLs on public hosts; rejects credentials, localhost and literal
/// private/service addresses. Domain names are additionally resolved and checked before the fetch.
fn validate_image_url(raw: &str) -> Result<reqwest::Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("пустой адрес изображения".into());
    }
    if trimmed.len() > 4096 {
        return Err("слишком длинный адрес изображения".into());
    }
    let url =
        reqwest::Url::parse(trimmed).map_err(|_| "некорректный адрес изображения".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("загружать можно только http(s)-изображения".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("адрес с логином и паролем не поддерживается".into());
    }
    let host = url
        .host_str()
        .ok_or_else(|| "в адресе изображения нет сервера".to_string())?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let host_lower = host.trim_end_matches('.').to_ascii_lowercase();
    if host_lower == "localhost" || host_lower.ends_with(".localhost") {
        return Err("адрес изображения ведёт на локальный компьютер".into());
    }
    if let Ok(ip) = host_lower.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err("адрес изображения ведёт в локальную или служебную сеть".into());
        }
    }
    Ok(url)
}

/// Picks a connectable public address: local/private/link-local answers are skipped individually
/// (a host may return both a public and a local address), and IPv4 is preferred because many
/// home networks resolve AAAA records without actually routing IPv6.
fn pick_public_address(addrs: &[SocketAddr]) -> Result<SocketAddr, String> {
    let mut public = addrs.iter().filter(|addr| !is_blocked_ip(addr.ip()));
    let first = public.next().ok_or_else(|| {
        "адрес изображения ведёт в локальную или служебную сеть — загрузка отключена".to_string()
    })?;
    if first.is_ipv4() {
        return Ok(*first);
    }
    Ok(addrs
        .iter()
        .find(|addr| addr.is_ipv4() && !is_blocked_ip(addr.ip()))
        .unwrap_or(first)
        .to_owned())
}

async fn resolve_public_address(host: &str, port: u16) -> Result<SocketAddr, String> {
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| "не удалось найти сервер изображения".to_string())?
        .collect();
    if addrs.is_empty() {
        return Err("не удалось найти сервер изображения".into());
    }
    pick_public_address(&addrs)
}

async fn fetch_remote_image_inner(raw: &str) -> Result<String, String> {
    let mut current = raw.trim().to_string();
    for hop in 0..=MAX_IMAGE_REDIRECTS {
        let url = validate_image_url(&current)?;
        let host = url
            .host_str()
            .ok_or_else(|| "в адресе изображения нет сервера".to_string())?
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        let port = url.port_or_known_default().unwrap_or(443);
        let addr = resolve_public_address(&host, port).await?;
        let mut builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            // Never route through an environment/system proxy: the proxy would resolve the host
            // itself and bypass the pinned, SSRF-checked address below.
            .no_proxy()
            .timeout(REMOTE_IMAGE_TIMEOUT)
            .connect_timeout(StdDuration::from_secs(8))
            .user_agent(format!("WBS-Mail/{APP_VERSION}"));
        // Pin the already-validated address so a second DNS answer cannot redirect us inward.
        if host.parse::<IpAddr>().is_err() {
            builder = builder.resolve(&host, addr);
        }
        let client = builder
            .build()
            .map_err(|e| format!("не удалось подготовить загрузку изображения: {e}"))?;
        let mut response = client
            .get(url.clone())
            .header(
                reqwest::header::ACCEPT,
                "image/avif,image/webp,image/png,image/jpeg,image/gif,image/*;q=0.8",
            )
            .send()
            .await
            .map_err(|e| format!("не удалось загрузить изображение: {e}"))?;
        let status = response.status();
        if status.is_redirection() {
            if hop == MAX_IMAGE_REDIRECTS {
                return Err("слишком много перенаправлений у изображения".into());
            }
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
                .ok_or_else(|| "сервер изображения вернул пустое перенаправление".to_string())?;
            let next = url
                .join(&location)
                .map_err(|_| "некорректное перенаправление изображения".to_string())?;
            current = next.to_string();
            continue;
        }
        if !status.is_success() {
            return Err(format!(
                "сервер изображения ответил кодом {}",
                status.as_u16()
            ));
        }
        if let Some(length) = response.content_length() {
            if length as usize > MAX_REMOTE_IMAGE_BYTES {
                return Err("изображение слишком большое (больше 8 МБ)".into());
            }
        }
        // No Content-Type gate here: CDNs often serve pictures as application/octet-stream.
        // The type is decided strictly by magic bytes below, so HTML/JS cannot pass as an image.
        let mut bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| format!("не удалось дочитать изображение: {e}"))?
        {
            if bytes.len().saturating_add(chunk.len()) > MAX_REMOTE_IMAGE_BYTES {
                return Err("изображение слишком большое (больше 8 МБ)".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.is_empty() {
            return Err("сервер вернул пустое изображение".into());
        }
        // Strictly by magic bytes: a server that labels HTML/JS as image/png must not get through.
        let mime = sniff_image_mime(&bytes)
            .ok_or_else(|| "ответ сервера не похож на изображение".to_string())?;
        return Ok(image_data_url(mime, &bytes));
    }
    Err("слишком много перенаправлений у изображения".into())
}

/// Downloads one remote picture for an HTML letter and returns it as a `data:` URL.
#[tauri::command]
async fn fetch_remote_image(url: String) -> Result<String, String> {
    let key = url.trim().to_string();
    validate_image_url(&key)?;
    if let Some(hit) = remote_image_cache()
        .lock()
        .ok()
        .and_then(|cache| cache.entries.get(&key).cloned())
    {
        return Ok(hit);
    }
    let data_url = fetch_remote_image_inner(&key).await?;
    if data_url.len() > MAX_REMOTE_IMAGE_CACHE_BYTES {
        return Ok(data_url);
    }
    if let Ok(mut cache) = remote_image_cache().lock() {
        if cache.entries.len() >= MAX_REMOTE_IMAGE_CACHE_ENTRIES
            || cache.bytes.saturating_add(data_url.len()) > MAX_REMOTE_IMAGE_CACHE_BYTES
        {
            cache.entries.clear();
            cache.bytes = 0;
        }
        if let Some(previous) = cache.entries.insert(key, data_url.clone()) {
            cache.bytes = cache.bytes.saturating_sub(previous.len());
        }
        cache.bytes = cache.bytes.saturating_add(data_url.len());
    }
    Ok(data_url)
}

#[derive(Debug, Clone, Serialize)]
struct InlineImage {
    content_id: String,
    filename: String,
    mime: String,
    data_url: String,
}

/// Returns image attachments of a message that can be shown in place of `cid:` references.
#[tauri::command]
async fn load_inline_images(
    state: State<'_, AppState>,
    message_id: i64,
) -> Result<Vec<InlineImage>, String> {
    let engine = state.active_engine()?;
    let rows = engine
        .store()
        .list_inline_attachments(message_id)
        .map_err(err_string)?;
    let mut total = 0usize;
    let mut out = Vec::new();
    for row in rows {
        if out.len() >= MAX_INLINE_IMAGES {
            break;
        }
        if row.data.is_empty() || row.data.len() > MAX_INLINE_IMAGE_BYTES {
            continue;
        }
        let Some(mime) = normalize_inline_image_mime(&row.mime, &row.data) else {
            continue;
        };
        total = total.saturating_add(row.data.len());
        if total > MAX_INLINE_IMAGE_TOTAL {
            break;
        }
        out.push(InlineImage {
            content_id: row.content_id,
            filename: row.filename,
            mime: mime.to_string(),
            data_url: image_data_url(mime, &row.data),
        });
    }
    Ok(out)
}

// ----- App logo: native window icon (taskbar / Alt+Tab) and Windows toast icon -----

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppLogoPayload {
    rgba_base64: String,
    png_base64: String,
    width: u32,
    height: u32,
}

/// Applies the logo variant selected in Settings to the native window icon and the Windows
/// notification icon. The web view rasterizes the vector logo (RGBA pixels + PNG), so the native
/// layer needs no image decoder and no extra bundled assets.
#[tauri::command]
fn set_app_logo(app: AppHandle, payload: AppLogoPayload) -> Result<(), String> {
    let width = payload.width;
    let height = payload.height;
    if width == 0 || height == 0 || width > 1024 || height > 1024 {
        return Err("некорректный размер логотипа".into());
    }
    let expected = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    let rgba = BASE64
        .decode(payload.rgba_base64.trim())
        .map_err(|_| "не удалось прочитать логотип".to_string())?;
    if rgba.len() != expected {
        return Err("некорректные данные логотипа".into());
    }
    #[cfg(not(target_os = "android"))]
    {
        let window = app
            .get_webview_window("main")
            .ok_or_else(|| "окно приложения не найдено".to_string())?;
        window
            .set_icon(tauri::image::Image::new_owned(rgba.clone(), width, height))
            .map_err(|e| format!("не удалось сменить значок окна: {e}"))?;
        // The tray icon follows the logo selected in Settings as well.
        if let Some(tray) = app.tray_by_id("wbs-mail-tray") {
            let _ = tray.set_icon(Some(tauri::image::Image::new_owned(rgba, width, height)));
        }
    }
    #[cfg(target_os = "android")]
    {
        let _ = rgba;
    }
    #[cfg(windows)]
    {
        let png = BASE64
            .decode(payload.png_base64.trim())
            .map_err(|_| "не удалось прочитать значок уведомлений".to_string())?;
        if png.len() < 24 || png.len() > 512 * 1024 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
            return Err("некорректный значок уведомлений".into());
        }
        let dir = app.path().app_data_dir().map_err(err_string)?;
        windows_toast::ensure_identity(&dir, Some(&png))?;
    }
    #[cfg(not(windows))]
    {
        let _ = payload.png_base64;
    }
    Ok(())
}

// ----- Real mailboxes: provider presets, connection test, account persistence, OAuth -----

/// Built-in services expect app passwords without separators; people often paste Google's
/// `abcd efgh ijkl mnop` form or copy invisible characters. Custom servers keep inner
/// characters untouched because spaces may be meaningful there.
fn normalize_app_password(raw: &str, provider: ProviderKind) -> String {
    if provider == ProviderKind::Custom {
        return raw.trim().to_string();
    }
    raw.chars()
        .filter(|ch| {
            !ch.is_whitespace()
                && !matches!(
                    ch,
                    '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}'
                )
        })
        .collect()
}

fn outlook_connect_message() -> &'static str {
    "Outlook и Microsoft 365 принимают только вход через браузер, а обычный пароль и пароль приложения отклоняют. В этой версии WBS Mail вход для Outlook ещё не настроен."
}

/// Turns protocol/network failures into concise Russian guidance without echoing secrets.
fn friendly_connect_message(raw: &str, auth_kind: AuthKind, provider: ProviderKind) -> String {
    let lower = raw.to_ascii_lowercase();
    let gmail = provider == ProviderKind::Gmail;
    if lower.contains("oauth access token has expired") || lower.contains("refresh token") {
        return "Вход через браузер больше не действует. Удалите ящик в разделе «Почта» и войдите заново.".into();
    }
    if provider == ProviderKind::Outlook && lower.contains("basic authentication is disabled") {
        return outlook_connect_message().into();
    }
    if gmail && (lower.contains("imap access is disabled") || lower.contains("enable imap")) {
        return "В Gmail отключён доступ по IMAP. Включите его: Gmail → Настройки → Пересылка и POP/IMAP → «Включить IMAP», затем попробуйте снова.".into();
    }
    if gmail && lower.contains("application-specific password") {
        return "Gmail требует именно пароль приложения из 16 букв. Включите двухэтапную аутентификацию и создайте пароль приложения в настройках аккаунта Google.".into();
    }
    if gmail
        && auth_kind == AuthKind::AppPassword
        && (lower.contains("web browser")
            || lower.contains("less secure")
            || lower.contains("weblogin"))
    {
        return "Gmail не принимает обычный пароль. Включите двухэтапную аутентификацию, создайте пароль приложения из 16 букв и введите его вместо обычного пароля.".into();
    }
    if lower.contains("imap login failed")
        || lower.contains("authentication failed")
        || lower.contains("authenticationfailed")
        || lower.contains("invalid credentials")
        || lower.contains("xoauth2")
        || lower.contains("login failed")
    {
        return match (auth_kind, provider) {
            (AuthKind::OAuth2, _) => {
                "Сервер не принял вход через браузер. Проверьте адрес ящика и доступ по IMAP."
                    .into()
            }
            (AuthKind::AppPassword, ProviderKind::Gmail) => {
                "Gmail не принял логин или пароль. Проверьте, что введён пароль приложения из 16 букв (не обычный пароль), двухэтапная аутентификация включена, а доступ по IMAP разрешён в настройках Gmail.".into()
            }
            (AuthKind::AppPassword, ProviderKind::Yandex) => {
                "Яндекс не принял логин или пароль. Нужен пароль приложения (обычный не подходит), а в Яндекс Почте включите доступ по IMAP и пароли приложений: Настройки → Почтовые программы. Новый пароль Яндекса начинает работать через 2–3 часа — если создали его только что, подождите.".into()
            }
            (AuthKind::AppPassword, ProviderKind::VkMail) => {
                "Mail.ru и VK Mail не принимают обычный пароль — нужен пароль для внешнего приложения. Создайте его: Настройки → Все настройки → Безопасность → Пароли для внешних приложений, доступ — «Полный доступ к Почте (IMAP, SMTP)». К аккаунту должен быть привязан телефон.".into()
            }
            (AuthKind::AppPassword, ProviderKind::Outlook) => outlook_connect_message().into(),
            (AuthKind::AppPassword, ProviderKind::ICloud) => {
                "Apple не принял логин или пароль. Нужен пароль приложения из 16 букв (не обычный пароль Apple ID): account.apple.com → «Вход и безопасность» → «Пароли приложений». Пароль можно вставить как есть, с дефисами.".into()
            }
            (AuthKind::AppPassword, ProviderKind::Yahoo) => {
                "Yahoo не принял логин или пароль. Нужен пароль приложения из 16 букв: login.yahoo.com/account/security → «Внешние подключения» → «Создать пароль приложения». Обычный пароль для почтовых программ не подходит.".into()
            }
            (AuthKind::AppPassword, ProviderKind::Custom) => {
                "Сервер не принял логин или пароль. Проверьте, что логин — полный адрес почты, пароль (или пароль приложения) верный, а доступ по IMAP включён в настройках почты.".into()
            }
        };
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return "Сервер не ответил вовремя. Проверьте адрес сервера и подключение к интернету."
            .into();
    }
    if lower.contains("tls") || lower.contains("certificate") || lower.contains("handshake") {
        return "Не удалось установить защищённое соединение (TLS). Проверьте адрес, порт и тип шифрования.".into();
    }
    if lower.contains("no such host")
        || lower.contains("failed to lookup")
        || lower.contains("dns")
        || lower.contains("name or service not known")
        || lower.contains("getaddrinfo")
        || lower.contains("no such device")
    {
        return "Не удалось найти сервер по этому адресу. Проверьте имя сервера.".into();
    }
    if lower.contains("actively refused")
        || lower.contains("connection refused")
        || lower.contains("connection reset")
        || lower.contains("os error 10061")
    {
        return "Сервер отклонил подключение. Проверьте адрес и порт.".into();
    }
    format!("Не удалось подключиться к почтовому серверу: {raw}")
}

fn friendly_store_message(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    #[cfg(target_os = "android")]
    let store_name = "Android Keystore";
    #[cfg(not(target_os = "android"))]
    let store_name = "Windows (Credential Manager)";
    if lower.contains("keyring") || lower.contains("secret store") || lower.contains("keystore") {
        format!("Не удалось сохранить пароль в системном хранилище {store_name}: {raw}")
    } else {
        format!("Не удалось сохранить ящик: {raw}")
    }
}

fn friendly_oauth_message(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("callback was not received in time") || lower.contains("timed out") {
        return "Время ожидания входа истекло (5 минут). Нажмите «Войти через браузер» ещё раз."
            .into();
    }
    if lower.contains("authorization was denied") {
        return "Провайдер отклонил вход. Разрешите доступ к почте в окне браузера и попробуйте снова.".into();
    }
    if lower.contains("state mismatch") {
        return "Ответ браузера не совпал с этим входом. Нажмите «Войти через браузер» ещё раз."
            .into();
    }
    if lower.contains("token exchange failed") {
        return "Не удалось обменять код входа на токены. Проверьте настройки OAuth-приложения: redirect URI http://127.0.0.1:53682/callback и права на IMAP/SMTP.".into();
    }
    if lower.contains("cannot bind loopback port") {
        return "Не удалось открыть локальный порт 53682 для входа. Возможно, его занимает другая программа; закройте её и попробуйте снова.".into();
    }
    format!("Вход через браузер не завершён: {raw}")
}

fn build_connect_account(
    provider: ProviderKind,
    email: &str,
    display_name: &str,
    auth_kind: AuthKind,
    custom: Option<&CustomServerInput>,
    now: DateTime<Utc>,
) -> Result<Account, String> {
    if provider == ProviderKind::Custom {
        let custom =
            custom.ok_or_else(|| "Укажите серверы IMAP и SMTP для своей почты.".to_string())?;
        return build_custom_account(
            email,
            display_name,
            auth_kind,
            ServerConfig::new(
                custom.imap_host.trim(),
                custom.imap_port,
                custom.imap_security,
            ),
            ServerConfig::new(
                custom.smtp_host.trim(),
                custom.smtp_port,
                custom.smtp_security,
            ),
            now,
        )
        .map_err(|error| error.to_string());
    }
    build_account(provider, email, display_name, auth_kind, now).map_err(|error| error.to_string())
}

/// Saves the verified account and runs the first sync. An authentication failure rolls the fresh
/// account back; a temporary network failure keeps it connected and returns a visible warning.
async fn save_and_sync_account(
    engine: Arc<Engine>,
    account: Account,
    secret: Secret,
) -> Result<ConnectOutcome, String> {
    let auth_kind = account.auth_kind;
    let provider = account.provider;
    engine
        .add_account(&account, &secret)
        .map_err(|error| friendly_store_message(&error.to_string()))?;
    match engine.sync_account(&account.id).await {
        Ok(report) => {
            let warning = if report.errors.is_empty() {
                None
            } else {
                Some(format!(
                    "Ящик подключён, но часть папок не синхронизировалась: {}",
                    report.errors.join("; ")
                ))
            };
            Ok(ConnectOutcome {
                account,
                report,
                warning,
            })
        }
        Err(SyncError::Auth(message)) | Err(SyncError::Unsupported(message)) => {
            let _ = engine.remove_account(&account.id);
            Err(friendly_connect_message(&message, auth_kind, provider))
        }
        Err(error) => Ok(ConnectOutcome {
            report: SyncReport {
                account_id: account.id.clone(),
                ..Default::default()
            },
            account,
            warning: Some(format!(
                "Ящик подключён, но первая синхронизация не удалась: {}. Попробуйте «Синхронизировать» позже.",
                friendly_connect_message(&error.to_string(), auth_kind, provider)
            )),
        }),
    }
}

/// Links from letters, the OAuth/about pages and update prompts are opened by the system browser.
/// Only `http`/`https` URLs with a real host are allowed: a shell handler must never receive
/// `file:`, `javascript:`, `ms-msdt:` or any other protocol that could launch a local program.
fn validate_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 4096 {
        return Err("Некорректная ссылка.".into());
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("Ссылка содержит недопустимые символы.".into());
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|_| "Некорректная ссылка.".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("Открывать можно только http(s)-ссылки.".into());
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err("В ссылке нет адреса сайта.".into());
    }
    Ok(())
}

/// Opens an external http(s) page (a link from a letter, GitHub, the WBS site) in the system browser.
#[tauri::command]
fn open_external_link(url: String) -> Result<(), String> {
    validate_external_url(&url)?;
    open_external_url(url.trim())
}

/// Result of a manual or startup update check against GitHub Releases.
#[derive(Debug, Clone, Serialize)]
struct UpdateInfo {
    available: bool,
    current_version: String,
    version: Option<String>,
    notes: Option<String>,
    date: Option<String>,
}

/// Progress of a signed update download/install, emitted as `mail:update-progress`.
#[derive(Debug, Clone, Serialize)]
struct UpdateProgress {
    phase: String,
    downloaded: u64,
    total: Option<u64>,
}

/// Checks the signed `latest.json` manifest on GitHub Releases (Windows desktop only).
#[cfg(windows)]
#[tauri::command]
async fn check_for_update(app: AppHandle) -> Result<UpdateInfo, String> {
    use tauri_plugin_updater::UpdaterExt;
    let update = app
        .updater()
        .map_err(|error| format!("Не удалось подготовить проверку обновлений: {error}"))?
        .check()
        .await
        .map_err(|error| format!("Не удалось проверить обновления: {error}"))?;
    Ok(match update {
        Some(update) => UpdateInfo {
            available: true,
            current_version: update.current_version.clone(),
            version: Some(update.version.clone()),
            notes: update.body.clone(),
            date: update.date.map(|date| date.to_string()),
        },
        None => UpdateInfo {
            available: false,
            current_version: APP_VERSION.to_string(),
            version: None,
            notes: None,
            date: None,
        },
    })
}

/// Checks the GitHub-hosted Android manifest (`android.json` in the latest release).
#[cfg(target_os = "android")]
#[tauri::command]
async fn check_for_update(app: AppHandle) -> Result<UpdateInfo, String> {
    // After the app restarts on a new version the previous update file is no longer needed;
    // drop it (and any stale `.part`/patch) so the cache does not grow by ~60 MB per update.
    if let Ok(cache) = app.path().app_cache_dir() {
        android_update::cleanup_update_cache(&cache.join("updates"), None);
    }
    let manifest = fetch_android_manifest().await?;
    let available = android_update::is_newer(&manifest.version, APP_VERSION);
    Ok(UpdateInfo {
        available,
        current_version: APP_VERSION.to_string(),
        version: if available {
            Some(manifest.version.clone())
        } else {
            None
        },
        notes: manifest.notes.clone(),
        date: manifest.date.clone(),
    })
}

#[cfg(not(any(windows, target_os = "android")))]
#[tauri::command]
fn check_for_update() -> Result<UpdateInfo, String> {
    Err("Автообновление доступно в Windows- и Android-версиях. На других системах обновите WBS Mail вручную.".into())
}

/// Loads durable UI preferences from app data (accent, logo, theme, accepted legal revision).
#[tauri::command]
fn load_ui_prefs(app: AppHandle) -> Result<UiPrefs, String> {
    let dir = app.path().app_data_dir().map_err(err_string)?;
    Ok(read_ui_prefs(&dir.join(UI_PREFS_FILE)).migrated())
}

/// Atomically saves UI preferences next to the mailbox database.
#[tauri::command]
fn save_ui_prefs(app: AppHandle, prefs: UiPrefs) -> Result<(), String> {
    let dir = app.path().app_data_dir().map_err(err_string)?;
    write_ui_prefs(&dir.join(UI_PREFS_FILE), &prefs)
}

fn translate_store_name() -> &'static str {
    #[cfg(target_os = "android")]
    {
        "Android Keystore"
    }
    #[cfg(not(target_os = "android"))]
    {
        "Windows (Credential Manager)"
    }
}

fn translate_keyring_error(error: impl std::fmt::Display) -> String {
    format!(
        "Не удалось обратиться к системному хранилищу {}: {}",
        translate_store_name(),
        error
    )
}

/// Returns the saved translation provider/folder and whether a key is stored; never the key.
#[tauri::command]
fn get_translate_settings(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<translate::TranslateSettings, String> {
    let dir = app.path().app_data_dir().map_err(err_string)?;
    let prefs = read_ui_prefs(&dir.join(UI_PREFS_FILE));
    let provider = translate::TranslateProvider::from_pref(prefs.translate_provider.as_deref());
    let has_key = state
        .translate_secrets
        .get(translate::TRANSLATE_KEY)
        .map_err(translate_keyring_error)?
        .is_some();
    Ok(translate::TranslateSettings {
        provider: provider.id().to_string(),
        folder_id: prefs
            .translate_folder_id
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty()),
        has_key,
    })
}

/// Stores (or clears, for an empty string) the translation API key in the platform secret store.
#[tauri::command]
fn set_translate_key(state: State<'_, AppState>, key: String) -> Result<bool, String> {
    let key = key.trim();
    if key.is_empty() {
        state
            .translate_secrets
            .delete(translate::TRANSLATE_KEY)
            .map_err(translate_keyring_error)?;
        return Ok(false);
    }
    if key.chars().count() > 512 || key.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(
            "Ключ выглядит некорректно: проверьте, что скопировали его целиком и без пробелов."
                .into(),
        );
    }
    state
        .translate_secrets
        .set(translate::TRANSLATE_KEY, &Secret::new(key.to_string()))
        .map_err(translate_keyring_error)?;
    Ok(true)
}

/// Removes the translation API key from the platform secret store.
#[tauri::command]
fn clear_translate_key(state: State<'_, AppState>) -> Result<(), String> {
    state
        .translate_secrets
        .delete(translate::TRANSLATE_KEY)
        .map_err(translate_keyring_error)
}

/// Translates the opened letter text (and subject) with the selected provider; the caller must
/// have shown the user the third-party data warning first.
#[tauri::command]
async fn translate_text(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    target: Option<String>,
) -> Result<translate::TranslateResult, String> {
    let dir = app.path().app_data_dir().map_err(err_string)?;
    let prefs = read_ui_prefs(&dir.join(UI_PREFS_FILE));
    let provider = translate::TranslateProvider::from_pref(prefs.translate_provider.as_deref());
    let key = if provider == translate::TranslateProvider::GoogleFree {
        None
    } else {
        state
            .translate_secrets
            .get(translate::TRANSLATE_KEY)
            .map_err(translate_keyring_error)?
            .map(|secret| secret.expose().to_string())
    };
    let folder = prefs
        .translate_folder_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    translate::translate_with(
        provider,
        key.as_deref(),
        folder,
        &text,
        target.as_deref().unwrap_or("ru"),
    )
    .await
}

/// Downloads the signed installer and verifies its signature without installing yet.
/// Emits `mail:update-progress` with `downloading` chunks and a final `verifying` phase.
#[cfg(windows)]
#[tauri::command]
async fn download_update(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_updater::UpdaterExt;
    {
        let state = app.state::<AppState>();
        let mut pending = state
            .pending_update
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *pending = None;
    }
    let update = app
        .updater()
        .map_err(|error| format!("Не удалось подготовить обновление: {error}"))?
        .check()
        .await
        .map_err(|error| format!("Не удалось проверить обновление: {error}"))?
        .ok_or_else(|| "Обновлений нет — установлена последняя версия WBS Mail.".to_string())?;
    let progress_app = app.clone();
    let finish_app = app.clone();
    let mut downloaded: u64 = 0;
    let bytes = update
        .download(
            move |chunk_len: usize, total: Option<u64>| {
                downloaded = downloaded.saturating_add(chunk_len as u64);
                let _ = progress_app.emit(
                    "mail:update-progress",
                    UpdateProgress {
                        phase: "downloading".into(),
                        downloaded,
                        total,
                    },
                );
            },
            move || {
                let _ = finish_app.emit(
                    "mail:update-progress",
                    UpdateProgress {
                        phase: "verifying".into(),
                        downloaded: 0,
                        total: None,
                    },
                );
            },
        )
        .await
        .map_err(|error| format!("Не удалось скачать обновление: {error}"))?;
    let state = app.state::<AppState>();
    let mut pending = state
        .pending_update
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *pending = Some(PendingUpdate {
        version: update.version.clone(),
        bytes,
    });
    Ok(())
}

/// Fetches and validates the Android update manifest from GitHub Releases.
#[cfg(target_os = "android")]
async fn fetch_android_manifest() -> Result<android_update::AndroidUpdateManifest, String> {
    let client = reqwest::Client::builder()
        .user_agent(format!("WBS-Mail/{APP_VERSION}"))
        .timeout(StdDuration::from_secs(20))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .map_err(|error| format!("Не удалось подготовить проверку обновлений: {error}"))?;
    let response = client
        .get(android_update::manifest_url())
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(|error| format!("Не удалось проверить обновления: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "Не удалось проверить обновления: GitHub ответил HTTP {}.",
            response.status().as_u16()
        ));
    }
    let manifest: android_update::AndroidUpdateManifest = response
        .json()
        .await
        .map_err(|error| format!("Некорректный манифест обновления Android: {error}"))?;
    if android_update::version_tuple(&manifest.version).is_none() {
        return Err("Некорректный манифест обновления Android: не указана версия.".into());
    }
    Ok(manifest)
}

/// Streams `url` into `dest`, emitting `mail:update-progress` at most every 200 ms.
#[cfg(target_os = "android")]
async fn download_update_file(
    client: &reqwest::Client,
    url: &str,
    size_hint: Option<u64>,
    dest: &std::path::Path,
    app: &AppHandle,
) -> Result<u64, String> {
    use std::io::Write;
    let mut response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/octet-stream")
        .send()
        .await
        .map_err(|error| format!("Не удалось скачать обновление: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "Не удалось скачать обновление: GitHub ответил HTTP {}.",
            response.status().as_u16()
        ));
    }
    let total = response.content_length().or(size_hint);
    let _ = app.emit(
        "mail:update-progress",
        UpdateProgress {
            phase: "downloading".into(),
            downloaded: 0,
            total,
        },
    );
    let mut file = std::fs::File::create(dest).map_err(err_string)?;
    let mut downloaded: u64 = 0;
    // Emit progress at most every 200 ms: forwarding every chunk to the Android WebView
    // floods its main thread and stalls the UI.
    let mut last_emit = std::time::Instant::now() - StdDuration::from_secs(1);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("Не удалось скачать обновление: {error}"))?
    {
        file.write_all(&chunk).map_err(err_string)?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if last_emit.elapsed() >= StdDuration::from_millis(200) {
            last_emit = std::time::Instant::now();
            let _ = app.emit(
                "mail:update-progress",
                UpdateProgress {
                    phase: "downloading".into(),
                    downloaded,
                    total,
                },
            );
        }
    }
    drop(file);
    let _ = app.emit(
        "mail:update-progress",
        UpdateProgress {
            phase: "downloading".into(),
            downloaded,
            total: total.or(Some(downloaded)),
        },
    );
    Ok(downloaded)
}

/// `true` when the file's SHA-256 equals the expected manifest hash.
#[cfg(target_os = "android")]
fn file_matches_sha256(path: &std::path::Path, expected: &str) -> Result<bool, String> {
    use sha2::Digest;
    use std::io::Read;
    let mut hasher = sha2::Sha256::new();
    let mut reader = std::fs::File::open(path).map_err(err_string)?;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer).map_err(err_string)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(actual.eq_ignore_ascii_case(expected))
}

#[cfg(target_os = "android")]
fn set_pending_apk(app: &AppHandle, path: std::path::PathBuf) {
    let state = app.state::<AppState>();
    let mut pending = state
        .pending_apk
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *pending = Some(PendingAndroidUpdate { path });
}

/// Downloads the Android APK to the app cache, verifies its SHA-256 and keeps it ready to install.
/// Emits `mail:update-progress` with `downloading` chunks and a final `verifying` phase.
#[cfg(target_os = "android")]
#[tauri::command]
async fn download_update(app: AppHandle) -> Result<(), String> {
    let manifest = fetch_android_manifest().await?;
    if !android_update::is_newer(&manifest.version, APP_VERSION) {
        return Err("Обновлений нет — установлена последняя версия WBS Mail.".into());
    }
    android_update::validate_apk_url(&manifest.url)?;
    let sha256 = manifest
        .sha256
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "В манифесте обновления нет контрольной суммы APK.".to_string())?;
    if !android_update::valid_sha256(sha256) {
        return Err("Некорректная контрольная сумма APK в манифесте обновления.".into());
    }
    let safe_version: String = manifest
        .version
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '.' || *ch == '-')
        .collect();
    if safe_version.is_empty() {
        return Err("Некорректная версия в манифесте обновления.".into());
    }
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(err_string)?
        .join("updates");
    std::fs::create_dir_all(&dir).map_err(err_string)?;
    // Never keep APKs from earlier updates around: the phone only needs the pending one.
    android_update::cleanup_update_cache(&dir, None);
    let path = dir.join(format!("wbs-mail-{safe_version}.apk"));
    let temp = dir.join(format!("wbs-mail-{safe_version}.apk.part"));
    let _ = std::fs::remove_file(&temp);
    let client = reqwest::Client::builder()
        .user_agent(format!("WBS-Mail/{APP_VERSION}"))
        .connect_timeout(StdDuration::from_secs(20))
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()
        .map_err(|error| format!("Не удалось подготовить загрузку обновления: {error}"))?;

    // Delta update: if the manifest carries a bsdiff patch from the installed version, download
    // just the patch, rebuild the full APK from the installed one and verify its SHA-256. Any
    // failure silently falls back to the regular full-APK download below.
    if let Some(patch) = manifest.patch.as_ref() {
        let from = patch.from.trim();
        if from == APP_VERSION && android_update::validate_apk_url(&patch.url).is_ok() {
            let patch_temp = dir.join(format!("wbs-mail-{safe_version}.patch.part"));
            let _ = std::fs::remove_file(&patch_temp);
            let patch_downloaded = match download_update_file(
                &client,
                &patch.url,
                patch.size,
                &patch_temp,
                &app,
            )
            .await
            {
                Ok(bytes) => bytes,
                Err(error) => {
                    eprintln!("[wbs-mail] delta patch download failed: {error}");
                    let _ = std::fs::remove_file(&patch_temp);
                    0
                }
            };
            if patch_downloaded > 0 {
                let _ = app.emit(
                    "mail:update-progress",
                    UpdateProgress {
                        phase: "verifying".into(),
                        downloaded: 0,
                        total: None,
                    },
                );
                match android_update::current_apk_path() {
                    Ok(installed) => {
                        match android_update::apply_bsdiff_patch(
                            std::path::Path::new(&installed),
                            &patch_temp,
                            &temp,
                        ) {
                            Ok(_) => {
                                let _ = std::fs::remove_file(&patch_temp);
                                match file_matches_sha256(&temp, sha256) {
                                    Ok(true) => {
                                        std::fs::rename(&temp, &path).map_err(err_string)?;
                                        set_pending_apk(&app, path);
                                        return Ok(());
                                    }
                                    Ok(false) => {
                                        eprintln!("[wbs-mail] delta patch result mismatch; downloading full APK");
                                        let _ = std::fs::remove_file(&temp);
                                    }
                                    Err(error) => {
                                        eprintln!("[wbs-mail] delta patch verify failed: {error}");
                                        let _ = std::fs::remove_file(&temp);
                                    }
                                }
                            }
                            Err(error) => {
                                eprintln!("[wbs-mail] delta patch apply failed: {error}");
                                let _ = std::fs::remove_file(&temp);
                                let _ = std::fs::remove_file(&patch_temp);
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("[wbs-mail] installed APK unavailable for delta: {error}");
                        let _ = std::fs::remove_file(&patch_temp);
                    }
                }
            }
        }
    }

    // Full APK (first install after 0.1.9, or fallback when the patch could not be used).
    android_update::cleanup_update_cache(&dir, None);
    let _ = std::fs::remove_file(&temp);
    download_update_file(&client, &manifest.url, manifest.size, &temp, &app).await?;
    let _ = app.emit(
        "mail:update-progress",
        UpdateProgress {
            phase: "verifying".into(),
            downloaded: 0,
            total: None,
        },
    );
    if !file_matches_sha256(&temp, sha256)? {
        let _ = std::fs::remove_file(&temp);
        return Err("Скачанный APK не совпал по контрольной сумме — обновление отменено.".into());
    }
    std::fs::rename(&temp, &path).map_err(err_string)?;
    set_pending_apk(&app, path);
    Ok(())
}

#[cfg(not(any(windows, target_os = "android")))]
#[tauri::command]
fn download_update() -> Result<(), String> {
    Err("Автообновление доступно в Windows- и Android-версиях. На других системах обновите WBS Mail вручную.".into())
}

/// Launches the signed NSIS installer for the previously downloaded update. On Windows the app
/// exits and the new version opens automatically after installation.
#[cfg(windows)]
#[tauri::command]
async fn install_downloaded_update(app: AppHandle) -> Result<String, String> {
    use tauri_plugin_updater::UpdaterExt;
    let pending = {
        let state = app.state::<AppState>();
        let mut guard = state
            .pending_update
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.take()
    }
    .ok_or_else(|| "Обновление ещё не скачано. Скачайте его заново.".to_string())?;
    let update = app
        .updater()
        .map_err(|error| format!("Не удалось подготовить обновление: {error}"))?
        .check()
        .await
        .map_err(|error| format!("Не удалось проверить обновление: {error}"))?
        .ok_or_else(|| "Обновлений нет — установлена последняя версия WBS Mail.".to_string())?;
    if update.version != pending.version {
        return Err(
            "На GitHub уже появилась другая версия. Закройте окно и проверьте обновления заново."
                .into(),
        );
    }
    let _ = app.emit(
        "mail:update-progress",
        UpdateProgress {
            phase: "installing".into(),
            downloaded: 0,
            total: None,
        },
    );
    update
        .install(&pending.bytes)
        .map_err(|error| format!("Не удалось установить обновление: {error}"))?;
    Ok("installer".into())
}

/// Opens the Android system installer for the previously downloaded, checksum-verified APK.
/// Returns `"installer"` (installer shown) or `"settings"` (install permission screen opened;
/// the activity resumes the installer when the user comes back).
#[cfg(target_os = "android")]
#[tauri::command]
fn install_downloaded_update(app: AppHandle) -> Result<String, String> {
    let path = {
        let state = app.state::<AppState>();
        let guard = state
            .pending_apk
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.as_ref() {
            Some(pending) => pending.path.clone(),
            None => return Err("Обновление ещё не скачано. Скачайте его заново.".into()),
        }
    };
    if !path.is_file() {
        return Err("Файл обновления не найден. Скачайте обновление ещё раз.".into());
    }
    let _ = app.emit(
        "mail:update-progress",
        UpdateProgress {
            phase: "installing".into(),
            downloaded: 0,
            total: None,
        },
    );
    android_update::install_apk(path.to_string_lossy().as_ref())
}

#[cfg(not(any(windows, target_os = "android")))]
#[tauri::command]
fn install_downloaded_update() -> Result<String, String> {
    Err("Автообновление доступно в Windows- и Android-версиях. На других системах обновите WBS Mail вручную.".into())
}

/// Opens an external URL in the user's default browser without a shell.
fn open_external_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map(|_| ())
            .map_err(err_string)
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(err_string)
    }
    #[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(err_string)
    }
    #[cfg(not(any(windows, target_os = "macos", all(unix, not(target_os = "android")))))]
    {
        let _ = url;
        Err("системный браузер на этой платформе недоступен".into())
    }
}

fn oauth_status_snapshot(status: &Mutex<OAuthFlowStatus>) -> OAuthFlowStatus {
    status
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Background half of the browser sign-in: wait for the loopback callback, exchange the code,
/// store the tokens in Credential Manager and run the first sync.
async fn run_oauth_flow(
    session: OAuthSession,
    account: Account,
    engine: Arc<Engine>,
    status: Arc<Mutex<OAuthFlowStatus>>,
) {
    let save_engine = engine.clone();
    let outcome: Result<ConnectOutcome, String> = async {
        let code = session
            .wait_for_callback(OAUTH_CALLBACK_TIMEOUT)
            .await
            .map_err(|error| friendly_oauth_message(&error.to_string()))?;
        let tokens = session
            .exchange_code(&code)
            .await
            .map_err(|error| friendly_oauth_message(&error.to_string()))?;
        save_and_sync_account(save_engine, account, tokens.encode()).await
    }
    .await;
    let mut guard = status
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.state == "cancelled" {
        // The user cancelled while the token exchange or first sync was finishing. The UI has
        // already closed this attempt, so undo a mailbox that was saved in that race.
        drop(guard);
        if let Ok(outcome) = outcome {
            let _ = engine.remove_account(&outcome.account.id);
        }
        return;
    }
    match outcome {
        Ok(outcome) => {
            guard.state = "connected".to_string();
            guard.message = None;
            guard.outcome = Some(outcome);
        }
        Err(message) => {
            guard.state = "failed".to_string();
            guard.message = Some(message);
            guard.outcome = None;
        }
    }
}

// ----- Settings: real liquid-glass backdrop, autostart and notification shortcuts -----

/// Applies the per-user Windows Acrylic backdrop with a tint that matches the active theme.
/// Falls back to Mica when Acrylic is unavailable (older Windows 10 builds). With WBSGlass on,
/// the native material is removed instead: like WBS Kit, the transparent window then shows the
/// desktop sharply through the web view's own dark veil and glass panels.
#[cfg(windows)]
fn apply_windows_glass(app: &AppHandle, theme: &str, wbsglass: bool) {
    use tauri::Manager;
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if wbsglass {
        let _ = window_vibrancy::clear_acrylic(&window);
        let _ = window_vibrancy::clear_mica(&window);
        return;
    }
    let tint = if theme == "light" {
        (232, 236, 250, 150)
    } else {
        (10, 13, 30, 128)
    };
    if window_vibrancy::apply_acrylic(&window, Some(tint)).is_err() {
        let _ = window_vibrancy::apply_mica(&window, Some(theme != "light"));
    }
}

/// Re-tints (or clears) the native Windows blur when the theme or WBSGlass mode changes.
#[tauri::command]
fn set_glass_tint(app: AppHandle, theme: String, wbsglass: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        apply_windows_glass(&app, &theme, wbsglass);
    }
    #[cfg(not(windows))]
    {
        let _ = (&app, &theme, wbsglass);
    }
    Ok(())
}

// ----- System tray: close hides the window; the tray menu restores it or quits -----

/// Creates the tray icon (desktop only). Left click opens the main window, the context menu has
/// «Открыть WBS Mail» and «Выйти». Android has no tray: closing the window quits as before.
#[cfg(not(target_os = "android"))]
fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let open = MenuItem::with_id(app, "tray-open", "Открыть WBS Mail", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "tray-quit", "Выйти", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    // 32×32 RGBA pixels of icons/32x32.png, so the tray needs no PNG decoder (no extra crates).
    let icon =
        tauri::image::Image::new_owned(include_bytes!("../icons/tray-32.rgba").to_vec(), 32, 32);
    TrayIconBuilder::with_id("wbs-mail-tray")
        .icon(icon)
        .tooltip("WBS Mail")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "tray-open" => show_main_window(app),
            "tray-quit" => quit_app(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// Creates the desktop main window on demand. Unlike a window declared in `tauri.conf.json`, a
/// window built here only spins up WebView2 processes while it exists: after closing to the tray
/// the window is destroyed and no `msedgewebview2.exe` remains until the user opens it again.
#[cfg(not(target_os = "android"))]
fn create_main_window(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    // The `main` window is declared in `tauri.conf.json` with `"create": false`, so Tauri
    // does not make it at startup (an `--autostart` launch stays windowless and WebView2-free).
    // Build it from that exact config on demand: `WebviewWindowBuilder::from_config` applies
    // every platform default Tauri uses for config-declared windows, including the Windows
    // `background_color` for transparent windows. A hand-built window misses those defaults:
    // its WBSGlass backdrop stops being composited and the window looks dark with the accent
    // edge lines showing through instead of the desktop blur.
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
        .ok_or(tauri::Error::WindowNotFound)?;
    let window = tauri::WebviewWindowBuilder::from_config(app, &config)?.build()?;
    Ok(window)
}

#[cfg(not(target_os = "android"))]
fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    match create_main_window(app) {
        Ok(window) => {
            if let Some(state) = app.try_state::<AppState>() {
                state.main_ready.store(false, Ordering::SeqCst);
            }
            #[cfg(windows)]
            {
                // Restore the saved native backdrop and theme for the freshly created window;
                // the logo/icon is re-applied by the web view after it loads, as at startup.
                let prefs = app
                    .path()
                    .app_data_dir()
                    .map(|dir| read_ui_prefs(&dir.join(UI_PREFS_FILE)).migrated())
                    .unwrap_or_default();
                let wbsglass_on = prefs
                    .wbsglass
                    .as_ref()
                    .and_then(|value| value.get("on"))
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false);
                apply_windows_glass(
                    app,
                    prefs.theme.as_deref().unwrap_or("dark"),
                    wbsglass_on,
                );
            }
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
        Err(error) => {
            eprintln!("WBS Mail: не удалось открыть главное окно: {error}");
        }
    }
}

#[cfg(not(target_os = "android"))]
fn quit_app(app: &AppHandle) {
    app.state::<AppState>()
        .quitting
        .store(true, Ordering::SeqCst);
    app.exit(0);
}

/// Updates whether the close button hides the window to the tray (the web side persists the
/// preference in `ui-prefs.json`; the native close handler only needs the live value).
#[tauri::command]
fn set_tray_behavior(state: State<AppState>, enabled: bool) {
    state.minimize_to_tray.store(enabled, Ordering::SeqCst);
}

/// Opens the Windows page where system notifications (and Focus Assist) can be toggled.
#[tauri::command]
fn open_notification_settings() -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg("ms-settings:notifications")
            .spawn()
            .map(|_| ())
            .map_err(err_string)
    }
    #[cfg(not(windows))]
    {
        Err("на этой платформе настройки уведомлений открываются средствами системы".into())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AutostartState {
    supported: bool,
    enabled: bool,
    command: Option<String>,
}

/// Per-user autostart through `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
/// No administrator rights, no scheduled tasks, no services: one registry value named "WBS Mail".
#[cfg(windows)]
fn autostart_state() -> AutostartState {
    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE_NAME: &str = "WBS Mail";
    let exe = std::env::current_exe().ok();
    let expected = exe
        .as_ref()
        .and_then(|path| path.to_str().map(|path| format!("\"{path}\" --autostart")));
    let stored: Option<String> = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .ok()
        .and_then(|key| key.get_value::<String, _>(VALUE_NAME).ok());
    let enabled = match (&stored, &expected) {
        (Some(value), Some(expected)) => {
            value.eq_ignore_ascii_case(expected) || value.eq_ignore_ascii_case(&exe_path(&exe))
        }
        _ => stored.is_some(),
    };
    AutostartState {
        supported: true,
        enabled,
        command: stored,
    }
}

#[cfg(windows)]
fn exe_path(exe: &Option<PathBuf>) -> String {
    exe.as_ref()
        .and_then(|path| path.to_str())
        .map(|path| format!("\"{path}\""))
        .unwrap_or_default()
}

#[cfg(not(windows))]
fn autostart_state() -> AutostartState {
    AutostartState {
        supported: false,
        enabled: false,
        command: None,
    }
}

#[tauri::command]
fn get_autostart() -> AutostartState {
    autostart_state()
}

#[tauri::command]
fn set_autostart(enabled: bool) -> Result<AutostartState, String> {
    #[cfg(windows)]
    {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
        use winreg::RegKey;
        const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
        const VALUE_NAME: &str = "WBS Mail";
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if enabled {
            let exe = std::env::current_exe().map_err(err_string)?;
            let exe = exe
                .to_str()
                .ok_or_else(|| "путь к WBS Mail содержит недопустимые символы".to_string())?;
            let (run_key, _) = hkcu.create_subkey(RUN_KEY).map_err(err_string)?;
            // Quoted path + --autostart: the app opens its window at sign-in without a console.
            run_key
                .set_value(VALUE_NAME, &format!("\"{exe}\" --autostart"))
                .map_err(err_string)?;
        } else {
            let run_key = match hkcu.open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE) {
                Ok(key) => key,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(autostart_state());
                }
                Err(error) => return Err(error.to_string()),
            };
            match run_key.delete_value(VALUE_NAME) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        Ok(autostart_state())
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("автозапуск поддерживается только в Windows".into())
    }
}

// ----- Attachments -----

/// One local file read by the drag-and-drop helper.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LocalAttachment {
    name: String,
    mime: String,
    size: u64,
    data_base64: String,
}

/// Maps a file name to a MIME type without pulling in a heavy guessing crate.
fn mime_from_name(name: &str) -> String {
    let extension = std::path::Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mime = match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "xml" => "application/xml",
        "zip" => "application/zip",
        "gz" | "tgz" => "application/gzip",
        "7z" => "application/x-7z-compressed",
        "rar" => "application/vnd.rar",
        "tar" => "application/x-tar",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "m4a" => "audio/mp4",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "exe" | "msi" => "application/octet-stream",
        _ => "application/octet-stream",
    };
    mime.to_string()
}

fn read_local_files_sync(paths: &[String]) -> Result<Vec<LocalAttachment>, String> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    if paths.len() > MAX_ATTACHMENT_COUNT {
        return Err(format!(
            "Слишком много файлов: можно прикрепить не больше {MAX_ATTACHMENT_COUNT} за раз."
        ));
    }
    let mut total = 0u64;
    let mut result = Vec::with_capacity(paths.len());
    for raw in paths {
        let path = std::path::Path::new(raw);
        let metadata =
            std::fs::metadata(path).map_err(|_| format!("Файл не найден: {}", path.display()))?;
        if !metadata.is_file() {
            return Err(format!(
                "Это не файл — папки прикреплять нельзя: {}",
                path.display()
            ));
        }
        let size = metadata.len();
        if size as usize > MAX_ATTACHMENT_BYTES {
            return Err(format!(
                "Файл «{}» больше 25 МБ — такой вкладыш не прикрепить.",
                path.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(raw)
            ));
        }
        total += size;
        if total as usize > MAX_TOTAL_ATTACHMENT_BYTES {
            return Err("Суммарный размер вложений больше 50 МБ.".to_string());
        }
        let bytes = std::fs::read(path).map_err(|error| {
            format!(
                "Не удалось прочитать «{}»: {error}",
                path.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(raw)
            )
        })?;
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("файл")
            .to_string();
        let mime = mime_from_name(&name);
        result.push(LocalAttachment {
            name,
            mime,
            size: bytes.len() as u64,
            data_base64: BASE64.encode(bytes),
        });
    }
    Ok(result)
}

/// Reads files dropped onto the window from Explorer and returns them base64-encoded.
#[tauri::command]
async fn read_local_files(paths: Vec<String>) -> Result<Vec<LocalAttachment>, String> {
    tauri::async_runtime::spawn_blocking(move || read_local_files_sync(&paths))
        .await
        .map_err(err_string)?
}

/// Attachment as it arrives from the web view (base64 instead of a JSON byte array).
#[derive(Debug, Clone, Deserialize)]
struct UploadAttachment {
    filename: String,
    #[serde(default)]
    mime: Option<String>,
    data_base64: String,
}

/// The compose form's draft before validation/decoding into the engine's `SendDraft`.
#[derive(Debug, Clone, Deserialize)]
struct UploadDraft {
    #[serde(default)]
    to: Vec<Address>,
    #[serde(default)]
    cc: Vec<Address>,
    #[serde(default)]
    bcc: Vec<Address>,
    #[serde(default)]
    subject: String,
    #[serde(default)]
    body_text: String,
    #[serde(default)]
    body_html: Option<String>,
    #[serde(default)]
    attachments: Vec<UploadAttachment>,
    #[serde(default)]
    in_reply_to: Option<String>,
    #[serde(default)]
    references: Vec<String>,
}

impl UploadDraft {
    fn into_send_draft(self) -> Result<SendDraft, String> {
        if self.attachments.len() > MAX_ATTACHMENT_COUNT {
            return Err(format!(
                "Слишком много вложений: можно прикрепить не больше {MAX_ATTACHMENT_COUNT}."
            ));
        }
        let mut total = 0usize;
        let mut attachments = Vec::with_capacity(self.attachments.len());
        for upload in self.attachments {
            let name = upload.filename.trim();
            let name = if name.is_empty() { "файл" } else { name };
            let data = BASE64
                .decode(upload.data_base64.as_bytes())
                .map_err(|_| format!("Вложение «{name}» повреждено при передаче."))?;
            if data.len() > MAX_ATTACHMENT_BYTES {
                return Err(format!(
                    "Файл «{name}» больше 25 МБ — такой вкладыш не прикрепить."
                ));
            }
            total += data.len();
            if total > MAX_TOTAL_ATTACHMENT_BYTES {
                return Err("Суммарный размер вложений больше 50 МБ.".to_string());
            }
            let mime = upload
                .mime
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty() && value.contains('/'))
                .unwrap_or_else(|| mime_from_name(name));
            attachments.push(OutgoingAttachment {
                filename: name.to_string(),
                mime,
                data,
            });
        }
        Ok(SendDraft {
            to: self.to,
            cc: self.cc,
            bcc: self.bcc,
            subject: self.subject,
            body_text: self.body_text,
            body_html: self.body_html,
            attachments,
            in_reply_to: self.in_reply_to,
            references: self.references,
        })
    }
}

/// Schedules a background sync of one account after an optimistic local action and notifies
/// the web view when it finishes.
fn spawn_sync(engine: Arc<Engine>, account_id: String, app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Wait for the current background/manual pass instead of skipping: that pass may have
        // already synced this account before the local action happened, and a skipped push
        // would then wait for the next minute tick. Passes stay sequential against the store.
        let lock = app.state::<AppState>().sync_lock.clone();
        let _guard = lock.lock_owned().await;
        match engine.sync_account(&account_id).await {
            Ok(report) => {
                deliver_arrivals(&app, &report.new_arrivals);
                let _ = app.emit("mail:synced", &report);
            }
            Err(error) => {
                let _ = app.emit(
                    "mail:sync-error",
                    SyncErrorEvent {
                        account_id,
                        message: error.to_string(),
                    },
                );
            }
        }
    });
}

#[tauri::command]
fn get_bootstrap(state: State<'_, AppState>) -> Result<Bootstrap, String> {
    build_bootstrap(&state)
}

#[tauri::command]
fn list_inbox(state: State<'_, AppState>, query: UnifiedQuery) -> Result<InboxPage, String> {
    state
        .active_engine()?
        .unified_inbox(&query)
        .map_err(err_string)
}

#[tauri::command]
async fn open_message(
    state: State<'_, AppState>,
    id: i64,
) -> Result<Option<MessageDetail>, String> {
    state
        .active_engine()?
        .open_message(id)
        .await
        .map_err(err_string)
}

#[tauri::command]
fn set_seen(
    state: State<'_, AppState>,
    app: AppHandle,
    id: i64,
    mailbox_id: String,
    seen: bool,
) -> Result<(), String> {
    let engine = state.active_engine()?;
    if let Some(op) = engine
        .mark_seen(id, &mailbox_id, seen)
        .map_err(err_string)?
    {
        spawn_sync(engine, op.account_id, app);
    }
    Ok(())
}

#[tauri::command]
fn set_flagged(
    state: State<'_, AppState>,
    app: AppHandle,
    id: i64,
    mailbox_id: String,
    flagged: bool,
) -> Result<(), String> {
    let engine = state.active_engine()?;
    if let Some(op) = engine
        .mark_flagged(id, &mailbox_id, flagged)
        .map_err(err_string)?
    {
        spawn_sync(engine, op.account_id, app);
    }
    Ok(())
}

#[tauri::command]
fn mark_answered(
    state: State<'_, AppState>,
    app: AppHandle,
    id: i64,
    mailbox_id: String,
    answered: bool,
) -> Result<(), String> {
    let engine = state.active_engine()?;
    if let Some(op) = engine
        .mark_answered(id, &mailbox_id, answered)
        .map_err(err_string)?
    {
        spawn_sync(engine, op.account_id, app);
    }
    Ok(())
}

#[tauri::command]
fn archive_message(
    state: State<'_, AppState>,
    app: AppHandle,
    id: i64,
    mailbox_id: String,
) -> Result<(), String> {
    let engine = state.active_engine()?;
    if let Some(op) = engine.archive(id, &mailbox_id).map_err(err_string)? {
        spawn_sync(engine, op.account_id, app);
    }
    Ok(())
}

#[tauri::command]
fn trash_message(
    state: State<'_, AppState>,
    app: AppHandle,
    id: i64,
    mailbox_id: String,
) -> Result<(), String> {
    let engine = state.active_engine()?;
    if let Some(op) = engine.trash(id, &mailbox_id).map_err(err_string)? {
        spawn_sync(engine, op.account_id, app);
    }
    Ok(())
}

#[tauri::command]
fn delete_forever(
    state: State<'_, AppState>,
    app: AppHandle,
    id: i64,
    mailbox_id: String,
) -> Result<(), String> {
    let engine = state.active_engine()?;
    if let Some(op) = engine.delete_forever(id, &mailbox_id).map_err(err_string)? {
        spawn_sync(engine, op.account_id, app);
    }
    Ok(())
}

/// Synchronizes every account sequentially and returns a per-account report. Waits for a running
/// background pass so two passes never overlap; new arrivals are announced through the same
/// native toast path as background sync.
#[tauri::command]
async fn sync_all(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<AccountSync>, String> {
    let engine = state.active_engine()?;
    let lock = state.sync_lock.clone();
    let _guard = lock.lock().await;
    let accounts = engine.list_accounts().map_err(err_string)?;
    let mut results = Vec::with_capacity(accounts.len());
    for overview in accounts {
        let account_id = overview.account.id.clone();
        match engine.sync_account(&account_id).await {
            Ok(report) => {
                deliver_arrivals(&app, &report.new_arrivals);
                let _ = app.emit("mail:synced", &report);
                results.push(AccountSync {
                    account_id,
                    ok: true,
                    report: Some(report),
                    error: None,
                });
            }
            Err(error) => results.push(AccountSync {
                account_id,
                ok: false,
                report: None,
                error: Some(error.to_string()),
            }),
        }
    }
    Ok(results)
}

#[tauri::command]
async fn send_mail(
    state: State<'_, AppState>,
    app: AppHandle,
    account_id: String,
    draft: UploadDraft,
) -> Result<SendReceipt, String> {
    let draft = draft.into_send_draft()?;
    let engine = state.active_engine()?;
    let receipt = engine.send(&account_id, draft).await.map_err(err_string)?;
    spawn_sync(engine, account_id, app);
    Ok(receipt)
}

#[tauri::command]
fn list_outbox(
    state: State<'_, AppState>,
    account_id: Option<String>,
) -> Result<Vec<OutboxItem>, String> {
    state
        .active_engine()?
        .outbox(account_id.as_deref())
        .map_err(err_string)
}

#[tauri::command]
async fn flush_outbox(
    state: State<'_, AppState>,
    account_id: Option<String>,
) -> Result<FlushOutboxReport, String> {
    state
        .active_engine()?
        .flush_outbox(account_id.as_deref())
        .await
        .map_err(err_string)
}

#[tauri::command]
fn list_provider_presets() -> Vec<ProviderPresetView> {
    all_presets()
        .iter()
        .map(|preset| {
            let (oauth_ready, oauth_env) = match preset.oauth_provider {
                Some(provider) => {
                    // Android connects mailboxes with app passwords for now: the browser OAuth
                    // loopback flow is desktop-only, so never advertise OAuth as ready on phones.
                    #[cfg(target_os = "android")]
                    let oauth_ready = false;
                    #[cfg(not(target_os = "android"))]
                    let oauth_ready = OAuthConfig::for_provider(provider).is_ok();
                    (oauth_ready, Some(provider.env_client_id().to_string()))
                }
                None => (false, None),
            };
            ProviderPresetView {
                preset: preset.clone(),
                color: preset.kind.suggested_color().to_string(),
                oauth_ready,
                oauth_env,
            }
        })
        .collect()
}

fn duplicate_account_error() -> String {
    "Этот ящик уже подключён. Удалите его в разделе «Почта» и добавьте снова, если нужно сменить пароль или войти заново.".to_string()
}

/// Tests IMAP login first, then saves the account (secret in Credential Manager, settings in
/// SQLite) and runs the first synchronization. Nothing is saved when the login test fails.
#[tauri::command]
async fn connect_account_password(
    state: State<'_, AppState>,
    request: ConnectPasswordRequest,
) -> Result<ConnectOutcome, String> {
    let engine = state.require_real_engine()?;
    let account = build_connect_account(
        request.provider,
        &request.email,
        &request.display_name,
        AuthKind::AppPassword,
        request.custom.as_ref(),
        Utc::now(),
    )?;
    if engine
        .store()
        .get_account(&account.id)
        .map_err(err_string)?
        .is_some()
    {
        return Err(duplicate_account_error());
    }
    let password = normalize_app_password(&request.password, request.provider);
    if password.is_empty() {
        return Err(match request.provider {
            ProviderKind::Custom => "Введите пароль от почты.".to_string(),
            _ => "Введите пароль приложения.".to_string(),
        });
    }
    let secret = Secret::new(password);
    let mailboxes = engine
        .backend()
        .list_mailboxes(&account, &secret)
        .await
        .map_err(|error| {
            friendly_connect_message(&error.to_string(), AuthKind::AppPassword, request.provider)
        })?;
    if mailboxes.is_empty() {
        return Err(
            "Сервер не вернул ни одной почтовой папки. Проверьте настройки IMAP.".to_string(),
        );
    }
    save_and_sync_account(engine, account, secret).await
}

/// Removes a real account from SQLite (messages, folders, queue) and its secret from Credential
/// Manager. Mail on the provider's server is untouched. Removing the last account returns to the welcome screen.
#[tauri::command]
fn remove_account(state: State<'_, AppState>, account_id: String) -> Result<Bootstrap, String> {
    let engine = state.require_real_engine()?;
    let removed = engine
        .remove_account(&account_id)
        .map_err(|error| format!("Не удалось удалить ящик: {error}"))?;
    if !removed {
        return Err("Ящик не найден — возможно, он уже удалён.".to_string());
    }
    build_bootstrap(&state)
}

/// Starts OAuth 2.0 + PKCE in the system browser with a loopback callback on `127.0.0.1:53682`.
/// The browser flow runs in the background; the wizard polls [`oauth_status`].
#[tauri::command]
async fn oauth_start(
    state: State<'_, AppState>,
    provider: ProviderKind,
    email: String,
    display_name: Option<String>,
) -> Result<OAuthStart, String> {
    let engine = state.require_real_engine()?;
    let preset = preset_for(provider);
    let oauth_provider = preset.oauth_provider.ok_or_else(|| {
        format!(
            "{} не поддерживает вход через браузер — используйте пароль приложения.",
            preset.label
        )
    })?;
    let account = build_account(
        provider,
        &email,
        display_name.as_deref().unwrap_or(""),
        AuthKind::OAuth2,
        Utc::now(),
    )
    .map_err(|error| error.to_string())?;
    if engine
        .store()
        .get_account(&account.id)
        .map_err(err_string)?
        .is_some()
    {
        return Err(duplicate_account_error());
    }
    let config = OAuthConfig::for_provider(oauth_provider).map_err(|_| {
        format!(
            "Вход через браузер для {} не настроен: не задан {}. Зарегистрируйте OAuth-приложение у провайдера и задайте переменные окружения (CLIENT_ID и, если нужно, CLIENT_SECRET) перед запуском WBS Mail.",
            preset.label,
            oauth_provider.env_client_id()
        )
    })?;

    // A new attempt replaces the previous one and frees the loopback port.
    {
        let mut guard = state.lock_oauth();
        if let Some(previous) = guard.take() {
            previous.task.abort();
            let mut previous_status = previous
                .status
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if previous_status.state == "waiting" {
                previous_status.state = "cancelled".to_string();
            }
        }
    }
    let _ =
        tauri::async_runtime::spawn_blocking(|| std::thread::sleep(StdDuration::from_millis(60)))
            .await;

    let session = OAuthSession::start(config, DEFAULT_LOOPBACK_PORT)
        .await
        .map_err(|error| friendly_oauth_message(&error.to_string()))?;
    let redirect_uri = session.redirect_uri().to_string();
    let authorize_url = session.authorize_url().to_string();
    let flow_id = format!(
        "oauth-{}-{}",
        std::process::id(),
        state.oauth_counter.fetch_add(1, Ordering::SeqCst) + 1
    );
    let browser_opened = open_external_url(&authorize_url).is_ok();
    let status = Arc::new(Mutex::new(OAuthFlowStatus {
        flow_id: flow_id.clone(),
        state: "waiting".to_string(),
        email: account.email.clone(),
        provider,
        redirect_uri: redirect_uri.clone(),
        message: None,
        outcome: None,
    }));
    let task_status = status.clone();
    let task_engine = engine;
    let task = tauri::async_runtime::spawn(async move {
        run_oauth_flow(session, account, task_engine, task_status).await;
    });
    {
        let mut guard = state.lock_oauth();
        if let Some(previous) = guard.replace(OAuthFlow {
            id: flow_id.clone(),
            authorize_url,
            status,
            task,
        }) {
            previous.task.abort();
            let mut previous_status = previous
                .status
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if previous_status.state == "waiting" {
                previous_status.state = "cancelled".to_string();
            }
        }
    }
    Ok(OAuthStart {
        flow_id,
        redirect_uri,
        browser_opened,
    })
}

#[tauri::command]
fn oauth_status(state: State<'_, AppState>, flow_id: String) -> Result<OAuthFlowStatus, String> {
    let guard = state.lock_oauth();
    let flow = guard
        .as_ref()
        .ok_or_else(|| "Вход через браузер не запущен или уже закрыт.".to_string())?;
    if flow.id != flow_id {
        return Err("Вход через браузер не найден. Начните вход заново.".to_string());
    }
    Ok(oauth_status_snapshot(&flow.status))
}

#[tauri::command]
fn oauth_reopen(state: State<'_, AppState>, flow_id: String) -> Result<(), String> {
    let url = {
        let guard = state.lock_oauth();
        let flow = guard
            .as_ref()
            .ok_or_else(|| "Вход через браузер не запущен или уже закрыт.".to_string())?;
        if flow.id != flow_id {
            return Err("Вход через браузер не найден. Начните вход заново.".to_string());
        }
        flow.authorize_url.clone()
    };
    open_external_url(&url)
}

#[tauri::command]
fn oauth_cancel(state: State<'_, AppState>, flow_id: String) -> Result<(), String> {
    let mut guard = state.lock_oauth();
    let Some(flow) = guard.as_ref() else {
        return Ok(());
    };
    if flow.id != flow_id {
        return Ok(());
    }
    // Only a still-waiting attempt can be cancelled. If the browser finished first, keep the
    // connected/failed flow in place so the next poll can deliver its result or error.
    let waiting = {
        let mut status = flow
            .status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if status.state == "waiting" {
            status.state = "cancelled".to_string();
            true
        } else {
            false
        }
    };
    if waiting {
        if let Some(flow) = guard.take() {
            flow.task.abort();
        }
    }
    Ok(())
}

/// Builds the persistent real-account engine (Windows Credential Manager / Android Keystore +
/// IMAP/SMTP).
#[cfg(any(windows, target_os = "android"))]
fn build_real_engine(db_path: &PathBuf) -> Result<Arc<Engine>, Box<dyn std::error::Error>> {
    let store = Store::open(db_path)?;
    #[cfg(windows)]
    let secrets: SharedSecretStore = Arc::new(KeyringSecretStore::new(REAL_KEYRING_SERVICE));
    #[cfg(target_os = "android")]
    let secrets: SharedSecretStore = Arc::new(android_secrets::AndroidSecretStore::new());
    Ok(Arc::new(Engine::new(
        store,
        secrets,
        Arc::new(ImapBackend::new()),
    )))
}

/// Secret store for the optional translation API key (same platform storages as passwords).
fn build_translate_secrets() -> SharedSecretStore {
    #[cfg(windows)]
    {
        Arc::new(KeyringSecretStore::new(REAL_KEYRING_SERVICE))
    }
    #[cfg(target_os = "android")]
    {
        Arc::new(android_secrets::AndroidSecretStore::new())
    }
    #[cfg(not(any(windows, target_os = "android")))]
    {
        Arc::new(MemorySecretStore::new())
    }
}

/// How often the Windows background scheduler syncs all accounts while the window may be closed.
#[cfg(windows)]
const BACKGROUND_SYNC_PERIOD: StdDuration = StdDuration::from_secs(60);

/// One quiet background pass: syncs every account sequentially if no other pass is running.
/// Errors and per-folder problems are ignored here; the tray process keeps sleeping between
/// passes and never pops up errors while the window is closed.
#[cfg(windows)]
async fn background_sync_pass(app: &AppHandle, engine: &Arc<Engine>) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let lock = state.sync_lock.clone();
    // Background never waits for a manual pass: try_lock skips this tick instead.
    let Ok(_guard) = lock.try_lock() else {
        return;
    };
    let accounts = match engine.list_accounts() {
        Ok(accounts) => accounts,
        Err(_) => return,
    };
    for overview in accounts {
        let account_id = overview.account.id.clone();
        if let Ok(report) = engine.sync_account(&account_id).await {
            deliver_arrivals(app, &report.new_arrivals);
            let _ = app.emit("mail:synced", &report);
        }
    }
}

/// Long-running Windows scheduler: sync right after startup, then every 60 seconds. Does not
/// depend on any window: the tray process alone receives mail and shows native Windows toasts.
#[cfg(windows)]
async fn background_sync_loop(app: AppHandle, engine: Arc<Engine>) {
    loop {
        background_sync_pass(&app, &engine).await;
        tokio::time::sleep(BACKGROUND_SYNC_PERIOD).await;
    }
}

// Exports the JNI entry points Tauri's Android runtime looks for; a no-op on desktop.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .on_window_event(|window, event| {
            #[cfg(not(target_os = "android"))]
            match event {
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    if window.label() != "main" {
                        return;
                    }
                    let state = window.app_handle().state::<AppState>();
                    if state.quitting.load(Ordering::SeqCst) {
                        return;
                    }
                    if state.minimize_to_tray.load(Ordering::SeqCst) {
                        // Close to tray: destroy the window completely so WebView2 processes exit
                        // and animations stop; only the light tray process keeps running.
                        api.prevent_close();
                        state.main_ready.store(false, Ordering::SeqCst);
                        let _ = window.destroy();
                    } else {
                        // Tray hiding is off: closing the window quits the app instead of leaving
                        // a windowless background process behind.
                        api.prevent_close();
                        state.quitting.store(true, Ordering::SeqCst);
                        window.app_handle().exit(0);
                    }
                }
                tauri::WindowEvent::Destroyed => {
                    if window.label() == "main" {
                        let state = window.app_handle().state::<AppState>();
                        state.main_ready.store(false, Ordering::SeqCst);
                    }
                }
                _ => {}
            }
            #[cfg(target_os = "android")]
            let _ = (window, event);
        })
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let saved_prefs = read_ui_prefs(&dir.join(UI_PREFS_FILE)).migrated();
            let wbsglass_on = saved_prefs
                .wbsglass
                .as_ref()
                .and_then(|value| value.get("on"))
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
            let minimize_to_tray = saved_prefs.minimize_to_tray.unwrap_or(true);
            // Older builds kept fictional mail in a throwaway demo database; wipe it so no
            // demo leftovers remain on disk now that the app works only with real mailboxes.
            let legacy_demo_db = dir.join(LEGACY_DEMO_DB_FILE);
            for suffix in ["", "-wal", "-shm"] {
                let path = PathBuf::from(format!("{}{suffix}", legacy_demo_db.display()));
                if path.exists() {
                    let _ = std::fs::remove_file(&path);
                }
            }
            #[cfg(windows)]
            {
                // Signed auto-updates from GitHub Releases (desktop Windows only).
                app.handle()
                    .plugin(tauri_plugin_updater::Builder::new().build())?;
                if let Err(error) = windows_toast::ensure_identity(&dir, None) {
                    eprintln!("WBS Mail: не удалось зарегистрировать Windows-уведомления: {error}");
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                if let Err(error) = setup_tray(app.handle()) {
                    eprintln!("WBS Mail: не удалось создать иконку в трее: {error}");
                }
            }
            #[cfg(target_os = "android")]
            let _ = (wbsglass_on, minimize_to_tray);
            let mut real_engine: Option<Arc<Engine>> = None;
            let mut real_support_note: Option<String> = None;
            #[cfg(any(windows, target_os = "android"))]
            {
                match build_real_engine(&dir.join(REAL_DB_FILE)) {
                    Ok(engine) => real_engine = Some(engine),
                    Err(error) => {
                        eprintln!("WBS Mail: не удалось открыть базу реальных ящиков: {error}");
                        real_support_note = Some(format!(
                            "Не удалось открыть хранилище реальных ящиков: {error}"
                        ));
                    }
                }
            }
            #[cfg(not(any(windows, target_os = "android")))]
            {
                real_support_note = Some(REAL_SUPPORT_NOTE_NON_WINDOWS.to_string());
            }
            app.manage(AppState {
                real_engine: real_engine.clone(),
                real_support_note,
                translate_secrets: build_translate_secrets(),
                oauth: Mutex::new(None),
                oauth_counter: AtomicUsize::new(0),
                minimize_to_tray: AtomicBool::new(minimize_to_tray),
                quitting: AtomicBool::new(false),
                sync_lock: Arc::new(tokio::sync::Mutex::new(())),
                notified_messages: Mutex::new(HashSet::new()),
                pending_taps: Mutex::new(VecDeque::new()),
                main_ready: AtomicBool::new(false),
                #[cfg(windows)]
                pending_update: Mutex::new(None),
                #[cfg(target_os = "android")]
                pending_apk: Mutex::new(None),
            });
            #[cfg(not(target_os = "android"))]
            {
                // «Запускать при входе в Windows» (--autostart) starts without any window and
                // therefore without WebView2: only the tray process and background sync exist.
                // A manual launch creates and shows the main window as usual.
                let autostart = std::env::args().any(|arg| arg == "--autostart");
                if !autostart {
                    if let Err(error) = create_main_window(app.handle()) {
                        eprintln!("WBS Mail: не удалось создать главное окно: {error}");
                    }
                }
            }
            #[cfg(windows)]
            {
                // Real OS backdrop blur behind the transparent WebView (liquid glass), unless
                // WBSGlass is on: then the desktop must show through sharply without Acrylic.
                // Applied only when the window exists (not on --autostart).
                apply_windows_glass(
                    app.handle(),
                    saved_prefs.theme.as_deref().unwrap_or("dark"),
                    wbsglass_on,
                );
                // Background mail acceptance runs in Rust regardless of any window: it wakes
                // every 60 seconds, syncs all accounts and shows native Windows toasts.
                if let Some(engine) = real_engine {
                    let handle = app.handle().clone();
                    tauri::async_runtime::spawn(background_sync_loop(handle, engine));
                }
            }
            #[cfg(target_os = "android")]
            let _ = (wbsglass_on, real_engine);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap,
            list_inbox,
            open_message,
            set_seen,
            set_flagged,
            mark_answered,
            archive_message,
            trash_message,
            delete_forever,
            sync_all,
            send_mail,
            list_outbox,
            flush_outbox,
            notify_incoming_mail,
            main_ready,
            read_local_files,
            get_autostart,
            set_autostart,
            open_notification_settings,
            set_glass_tint,
            set_tray_behavior,
            list_provider_presets,
            connect_account_password,
            remove_account,
            oauth_start,
            oauth_status,
            oauth_reopen,
            oauth_cancel,
            open_external_link,
            check_for_update,
            download_update,
            install_downloaded_update,
            load_ui_prefs,
            save_ui_prefs,
            get_translate_settings,
            set_translate_key,
            clear_translate_key,
            translate_text,
            load_inline_images,
            fetch_remote_image,
            set_app_logo
        ])
        .build(tauri::generate_context!())
        .expect("error while building WBS Mail");
    app.run(|app_handle, event| {
        // Closing the last window (close-to-tray destroys it) must not end the tray process.
        // Explicit shutdowns via quit_app/app.exit carry an exit code and are allowed through.
        #[cfg(not(target_os = "android"))]
        if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
            let quitting = app_handle
                .try_state::<AppState>()
                .map(|state| state.quitting.load(Ordering::SeqCst))
                .unwrap_or(false);
            if code.is_none() && !quitting {
                api.prevent_exit();
            }
        }
        #[cfg(target_os = "android")]
        let _ = (app_handle, event);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vpn_fake_ip_and_ipv6_fallback_are_allowed_for_letter_images() {
        // VPN clients with fake-IP DNS (sing-box, Clash, Amnezia, …) resolve tunneled hosts to
        // 198.18.0.0/15; such addresses must stay loadable.
        assert!(!is_blocked_ipv4("198.18.14.74".parse().unwrap()));
        assert!(is_blocked_ipv4("192.168.1.1".parse().unwrap()));
        let v6: SocketAddr = "[2606:4700::1111]:443".parse().unwrap();
        let v4: SocketAddr = "93.184.216.34:443".parse().unwrap();
        let private: SocketAddr = "192.168.1.10:443".parse().unwrap();
        // IPv4 is preferred over IPv6 when both are public; a private answer is skipped, not fatal.
        assert_eq!(pick_public_address(&[v6, v4]).unwrap(), v4);
        assert_eq!(pick_public_address(&[private, v4]).unwrap(), v4);
        assert_eq!(pick_public_address(&[private, v6]).unwrap(), v6);
        assert!(pick_public_address(&[private, "127.0.0.1:443".parse().unwrap()]).is_err());
    }

    fn upload(data: &str) -> UploadAttachment {
        UploadAttachment {
            filename: "данные.txt".into(),
            mime: Some("text/plain".into()),
            data_base64: BASE64.encode(data.as_bytes()),
        }
    }

    #[test]
    fn upload_draft_decodes_base64_attachments_for_the_engine() {
        let draft = UploadDraft {
            to: vec![Address {
                name: Some("Анна".into()),
                email: "anna@example.org".into(),
            }],
            cc: vec![],
            bcc: vec![],
            subject: "С вложением".into(),
            body_text: "Привет".into(),
            body_html: None,
            attachments: vec![upload("вложение")],
            in_reply_to: None,
            references: vec![],
        };
        let converted = draft.into_send_draft().expect("draft");
        assert_eq!(converted.attachments.len(), 1);
        assert_eq!(converted.attachments[0].filename, "данные.txt");
        assert_eq!(converted.attachments[0].mime, "text/plain");
        assert_eq!(converted.attachments[0].data, "вложение".as_bytes());
    }

    #[test]
    fn upload_draft_rejects_corrupt_base64_and_fills_missing_mime() {
        let mut broken = upload("x");
        broken.data_base64 = "не-base64!!!".into();
        let draft = UploadDraft {
            to: vec![],
            cc: vec![],
            bcc: vec![],
            subject: String::new(),
            body_text: String::new(),
            body_html: None,
            attachments: vec![broken],
            in_reply_to: None,
            references: vec![],
        };
        assert!(draft.into_send_draft().is_err());

        let mut no_mime = upload("x");
        no_mime.filename = "фото.png".into();
        no_mime.mime = None;
        let draft = UploadDraft {
            to: vec![],
            cc: vec![],
            bcc: vec![],
            subject: String::new(),
            body_text: String::new(),
            body_html: None,
            attachments: vec![no_mime],
            in_reply_to: None,
            references: vec![],
        };
        let converted = draft.into_send_draft().expect("draft");
        assert_eq!(converted.attachments[0].mime, "image/png");
    }

    #[test]
    fn mime_from_name_covers_common_types() {
        assert_eq!(mime_from_name("photo.JPG"), "image/jpeg");
        assert_eq!(mime_from_name("report.pdf"), "application/pdf");
        assert_eq!(mime_from_name("archive.tar.gz"), "application/gzip");
        assert_eq!(mime_from_name("без-расширения"), "application/octet-stream");
    }

    #[test]
    fn read_local_files_reads_a_file_and_rejects_a_directory() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("wbs-mail-test-{}.txt", std::process::id()));
        std::fs::write(&path, b"hello").expect("write");
        let files = read_local_files_sync(&[path.to_string_lossy().into_owned()]).expect("read");
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, path.file_name().unwrap().to_string_lossy());
        assert_eq!(files[0].size, 5);
        assert_eq!(BASE64.decode(&files[0].data_base64).unwrap(), b"hello");
        assert!(read_local_files_sync(&[dir.to_string_lossy().into_owned()]).is_err());
        assert!(read_local_files_sync(&[dir
            .join("wbs-mail-missing-file.bin")
            .to_string_lossy()
            .into_owned()])
        .is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn friendly_connect_message_localizes_common_failures() {
        assert!(friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: invalid credentials",
            AuthKind::AppPassword,
            ProviderKind::Gmail
        )
        .contains("пароль приложения"));
        assert!(friendly_connect_message(
            "authentication failed: OAuth access token has expired; sign in again",
            AuthKind::OAuth2,
            ProviderKind::Gmail
        )
        .contains("больше не действует"));
        assert!(friendly_connect_message(
            "network error: IMAP connect to imap.test:993 timed out",
            AuthKind::AppPassword,
            ProviderKind::Gmail
        )
        .contains("не ответил вовремя"));
        assert!(friendly_connect_message(
            "TLS handshake failed: invalid peer certificate",
            AuthKind::AppPassword,
            ProviderKind::Gmail
        )
        .contains("TLS"));
        assert!(friendly_connect_message(
            "No such host is known. (os error 11001)",
            AuthKind::AppPassword,
            ProviderKind::Gmail
        )
        .contains("найти сервер"));
        assert!(friendly_connect_message(
            "No connection could be made because the target machine actively refused it.",
            AuthKind::AppPassword,
            ProviderKind::Gmail
        )
        .contains("отклонил подключение"));
        assert!(friendly_connect_message(
            "unexpected wire failure",
            AuthKind::AppPassword,
            ProviderKind::Gmail
        )
        .contains("unexpected wire failure"));
    }

    #[test]
    fn gmail_auth_failures_explain_app_password_and_imap() {
        let invalid = friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: no response: [AUTHENTICATIONFAILED] Invalid credentials (Failure)",
            AuthKind::AppPassword,
            ProviderKind::Gmail,
        );
        assert!(invalid.contains("16 букв"), "{invalid}");
        assert!(invalid.contains("пароль приложения"), "{invalid}");
        assert!(invalid.contains("IMAP"), "{invalid}");

        let disabled = friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: no response: [ALERT] IMAP access is disabled for this account",
            AuthKind::AppPassword,
            ProviderKind::Gmail,
        );
        assert!(disabled.contains("отключён доступ по IMAP"), "{disabled}");
        assert!(disabled.contains("Включить IMAP"), "{disabled}");

        let app_specific = friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: no response: [ALERT] Application-specific password required",
            AuthKind::AppPassword,
            ProviderKind::Gmail,
        );
        assert!(app_specific.contains("16 букв"), "{app_specific}");
        assert!(app_specific.contains("двухэтапную"), "{app_specific}");

        let regular = friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: no response: Please log in with your web browser and then try again",
            AuthKind::AppPassword,
            ProviderKind::Gmail,
        );
        assert!(regular.contains("обычный пароль"), "{regular}");
        assert!(regular.contains("16 букв"), "{regular}");

        // Other providers keep the generic wording without Gmail-specific advice.
        let other = friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: invalid credentials",
            AuthKind::AppPassword,
            ProviderKind::Yandex,
        );
        assert!(other.contains("пароль приложения"), "{other}");
        assert!(!other.contains("16 букв"), "{other}");
        assert!(!other.contains("Gmail"), "{other}");
    }

    #[test]
    fn auth_failures_explain_app_passwords_for_every_provider() {
        let yandex = friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: no response: [AUTHENTICATIONFAILED] LOGIN invalid credentials or IMAP is disabled sc=Bgi4J10Z08c0_2026-12-28-10-42_mail-imap-production-main-681",
            AuthKind::AppPassword,
            ProviderKind::Yandex,
        );
        assert!(yandex.contains("Яндекс"), "{yandex}");
        assert!(yandex.contains("пароль приложения"), "{yandex}");
        assert!(yandex.contains("IMAP"), "{yandex}");
        assert!(yandex.contains("2–3 часа"), "{yandex}");
        assert!(!yandex.contains("Gmail"), "{yandex}");

        let vk = friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: no response: [AUTHENTICATIONFAILED] NEOBHODIM parol prilozheniya https://help.mail.ru/mail/security/protection/external / Application password is REQUIRED",
            AuthKind::AppPassword,
            ProviderKind::VkMail,
        );
        assert!(vk.contains("внешнего приложения"), "{vk}");
        assert!(vk.contains("телефон"), "{vk}");
        assert!(vk.contains("Полный доступ к Почте (IMAP, SMTP)"), "{vk}");

        let icloud = friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: no response: [AUTHENTICATIONFAILED] Authentication Failed",
            AuthKind::AppPassword,
            ProviderKind::ICloud,
        );
        assert!(icloud.contains("Apple"), "{icloud}");
        assert!(icloud.contains("16 букв"), "{icloud}");
        assert!(icloud.contains("дефис"), "{icloud}");

        let yahoo = friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: no response: [AUTHENTICATIONFAILED] LOGIN Invalid credentials",
            AuthKind::AppPassword,
            ProviderKind::Yahoo,
        );
        assert!(yahoo.contains("Yahoo"), "{yahoo}");
        assert!(yahoo.contains("16 букв"), "{yahoo}");
        assert!(yahoo.contains("Внешние подключения"), "{yahoo}");

        let outlook = friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: no response: Basic authentication is disabled.",
            AuthKind::AppPassword,
            ProviderKind::Outlook,
        );
        assert!(outlook.contains("Outlook"), "{outlook}");
        assert!(outlook.contains("браузер"), "{outlook}");
        assert!(!outlook.contains("WBSMAIL"), "{outlook}");
        let outlook_bare = friendly_connect_message(
            "Basic authentication is disabled.",
            AuthKind::AppPassword,
            ProviderKind::Outlook,
        );
        assert!(outlook_bare.contains("браузер"), "{outlook_bare}");

        let custom = friendly_connect_message(
            "protocol error: authentication failed: IMAP login failed: invalid credentials",
            AuthKind::AppPassword,
            ProviderKind::Custom,
        );
        assert!(custom.contains("полный адрес почты"), "{custom}");
        assert!(!custom.contains("Gmail"), "{custom}");
        assert!(!custom.contains("16 букв"), "{custom}");
    }

    #[test]
    fn external_links_allow_web_pages_and_reject_other_schemes() {
        // Links from letters (any site), official app-password pages and the project pages all
        // open in the system browser; only real http(s) URLs with a host are accepted.
        for url in [
            "https://ozon.ru/myorderdetails?order=0115191808&shipment_id=1",
            "http://example.org/path",
            "https://myaccount.google.com/apppasswords?hl=ru",
            "https://id.yandex.ru/security/app-passwords",
            "https://account.mail.ru/user/2-step-auth/passwords/",
            "https://account.apple.com/",
            "https://login.yahoo.com/account/security",
            "https://github.com/woparh/wbs-mail/releases/latest",
            "https://wopblockstudio.ru",
        ] {
            assert!(validate_external_url(url).is_ok(), "{url}");
        }
        for url in [
            "file:///C:/Windows/System32/cmd.exe",
            "javascript:alert(1)",
            "ms-msdt:/id",
            "data:text/html,<h1>x</h1>",
            "ftp://example.com/file.txt",
            "https://",
            "https://example.org/a b",
            "https://example.org/\nnext",
            "",
        ] {
            assert!(validate_external_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn normalize_app_password_strips_spaces_and_invisible_characters_for_presets() {
        assert_eq!(
            normalize_app_password("abcd efgh ijkl mnop", ProviderKind::Gmail),
            "abcdefghijklmnop"
        );
        assert_eq!(
            normalize_app_password(
                "  ab\u{00A0}cd\u{200B}efgh\u{FEFF}ijkl\u{200B}mnop\n",
                ProviderKind::Gmail
            ),
            "abcdefghijklmnop"
        );
        assert_eq!(
            normalize_app_password(" pass word ", ProviderKind::Yandex),
            "password"
        );
        // Spaces can be meaningful for custom servers, so only the ends are trimmed.
        assert_eq!(
            normalize_app_password("  pa ss word  ", ProviderKind::Custom),
            "pa ss word"
        );
        assert_eq!(
            normalize_app_password(" \u{200B}  ", ProviderKind::Gmail),
            ""
        );
    }

    #[test]
    fn friendly_oauth_message_explains_timeout_and_port_conflicts() {
        assert!(friendly_oauth_message(
            "operation timed out: OAuth callback was not received in time"
        )
        .contains("5 минут"));
        assert!(
            friendly_oauth_message("OAuth: cannot bind loopback port 53682: address in use")
                .contains("порт 53682")
        );
        assert!(
            friendly_oauth_message("OAuth: authorization was denied: access_denied")
                .contains("отклонил вход")
        );
        assert!(
            friendly_oauth_message("OAuth: token exchange failed: invalid_grant")
                .contains("redirect URI")
        );
    }

    #[test]
    fn build_connect_account_handles_presets_and_custom_servers() {
        let gmail = build_connect_account(
            ProviderKind::Gmail,
            "user@gmail.com",
            "Андрей",
            AuthKind::AppPassword,
            None,
            Utc::now(),
        )
        .expect("gmail account");
        assert_eq!(gmail.imap.host, "imap.gmail.com");
        assert_eq!(gmail.smtp.host, "smtp.gmail.com");
        assert_eq!(gmail.username, "user@gmail.com");
        assert_eq!(gmail.display_name, "Андрей");

        let outlook = build_connect_account(
            ProviderKind::Outlook,
            "user@outlook.com",
            "",
            AuthKind::AppPassword,
            None,
            Utc::now(),
        );
        assert!(outlook
            .expect_err("outlook requires OAuth")
            .contains("не поддерживает"));

        let missing_custom = build_connect_account(
            ProviderKind::Custom,
            "user@example.org",
            "",
            AuthKind::AppPassword,
            None,
            Utc::now(),
        );
        assert!(missing_custom
            .expect_err("custom servers are required")
            .contains("IMAP"));

        let custom = CustomServerInput {
            imap_host: "  imap.example.org ".into(),
            imap_port: 993,
            imap_security: ConnectionSecurity::Tls,
            smtp_host: "smtp.example.org".into(),
            smtp_port: 587,
            smtp_security: ConnectionSecurity::StartTls,
        };
        let account = build_connect_account(
            ProviderKind::Custom,
            "user@example.org",
            "Андрей",
            AuthKind::AppPassword,
            Some(&custom),
            Utc::now(),
        )
        .expect("custom account");
        assert_eq!(account.provider, ProviderKind::Custom);
        assert_eq!(account.imap.host, "imap.example.org");
        assert_eq!(account.imap.port, 993);
        assert_eq!(account.smtp.port, 587);
        assert_eq!(account.smtp.security, ConnectionSecurity::StartTls);
        assert_eq!(account.username, "user@example.org");

        let bad = CustomServerInput {
            imap_host: "imap example.org".into(),
            ..custom
        };
        assert!(build_connect_account(
            ProviderKind::Custom,
            "user@example.org",
            "",
            AuthKind::AppPassword,
            Some(&bad),
            Utc::now(),
        )
        .is_err());
    }

    #[test]
    fn provider_presets_expose_oauth_metadata_without_secrets() {
        let views = list_provider_presets();
        assert_eq!(views.len(), 7);
        let gmail = views
            .iter()
            .find(|view| view.preset.kind == ProviderKind::Gmail)
            .expect("gmail preset");
        assert!(gmail.preset.auth_modes.contains(&AuthKind::OAuth2));
        assert_eq!(gmail.oauth_env.as_deref(), Some("WBSMAIL_GOOGLE_CLIENT_ID"));
        assert_eq!(gmail.preset.kind.as_str(), "gmail");
        let outlook = views
            .iter()
            .find(|view| view.preset.kind == ProviderKind::Outlook)
            .expect("outlook preset");
        assert_eq!(outlook.preset.auth_modes, vec![AuthKind::OAuth2]);
        let icloud = views
            .iter()
            .find(|view| view.preset.kind == ProviderKind::ICloud)
            .expect("icloud preset");
        assert_eq!(icloud.oauth_env, None);
        assert!(!icloud.oauth_ready);
        let json = serde_json::to_string(&views).expect("serialize presets");
        assert!(json.contains("\"kind\":\"icloud\""));
        assert!(json.contains("\"auth_modes\":[\"oauth2\"]"));
        assert!(!json.to_ascii_lowercase().contains("client_secret"));
    }

    #[test]
    fn save_and_sync_account_round_trips_with_mock_backend() {
        use wbs_mail_domain::FolderRole;
        use wbs_mail_protocol::{account_secret_key, SecretStore};

        let backend = Arc::new(MockBackend::new());
        let secrets = Arc::new(MemorySecretStore::new());
        let engine = Arc::new(Engine::new(
            Store::open_in_memory().expect("store"),
            secrets.clone(),
            backend.clone(),
        ));
        let account = build_account(
            ProviderKind::Yandex,
            "user@yandex.ru",
            "Андрей",
            AuthKind::AppPassword,
            Utc::now(),
        )
        .expect("account");
        backend.insert_account(
            &account.id,
            &[("INBOX", FolderRole::Inbox), ("Sent", FolderRole::Sent)],
        );
        let outcome = tauri::async_runtime::block_on(save_and_sync_account(
            engine.clone(),
            account.clone(),
            Secret::new("fake-app-password"),
        ))
        .expect("connected");
        assert_eq!(outcome.account.email, "user@yandex.ru");
        assert_eq!(outcome.report.mailboxes_synced, 2);
        assert!(outcome.warning.is_none());
        assert!(engine.list_accounts().expect("accounts").len() == 1);
        assert!(secrets
            .get(&account_secret_key(&account.id))
            .expect("secret lookup")
            .is_some());

        assert!(engine.remove_account(&account.id).expect("remove"));
        assert!(engine.list_accounts().expect("accounts").is_empty());
        assert!(secrets
            .get(&account_secret_key(&account.id))
            .expect("secret lookup")
            .is_none());
    }

    #[cfg(windows)]
    #[test]
    fn windows_keyring_store_round_trips_and_deletes_test_secret() {
        use wbs_mail_protocol::{KeyringSecretStore, SecretStore};

        let service = format!("wbs-mail-selftest-{}", std::process::id());
        let store = KeyringSecretStore::new(service);
        let key = "selftest-secret";
        store
            .set(key, &Secret::new("selftest-fake-value"))
            .expect("write test secret to Credential Manager");
        let value = store
            .get(key)
            .expect("read test secret")
            .map(|secret| secret.expose().to_string());
        let _ = store.delete(key);
        assert_eq!(value.as_deref(), Some("selftest-fake-value"));
        assert!(store.get(key).expect("read after delete").is_none());
    }

    #[test]
    fn ui_prefs_round_trip_replace_and_corrupt_fallback() {
        let dir = std::env::temp_dir().join(format!("wbs-mail-prefs-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(UI_PREFS_FILE);
        assert_eq!(read_ui_prefs(&path), UiPrefs::default());

        let first = UiPrefs {
            theme: Some("dark".into()),
            accent: Some("coral".into()),
            logo: Some("space".into()),
            legal_accepted: Some("2026-12-28.3".into()),
            whats_new_seen: Some("0.1.4".into()),
            last_run_version: Some("0.1.4".into()),
            snow: Some(false),
            wbsglass: Some(serde_json::json!({
                "on": true,
                "frost": 70,
                "tint": 50,
                "refract": 67,
                "sat": 50,
                "surface": 62,
                "flat": false,
                "freeze": true
            })),
            hyperglass: None,
            minimize_to_tray: Some(false),
            notifications: Some(true),
            translate_provider: Some("deepl".into()),
            translate_auto: Some(true),
            translate_folder_id: Some("b1g-folder".into()),
            translate_warned: Some(true),
        };
        write_ui_prefs(&path, &first).expect("write prefs");
        assert_eq!(read_ui_prefs(&path), first);

        let second = UiPrefs {
            theme: Some("light".into()),
            logo: Some("white".into()),
            ..first.clone()
        };
        write_ui_prefs(&path, &second).expect("replace prefs");
        assert_eq!(read_ui_prefs(&path), second);
        assert!(!path.with_extension("json.tmp").exists());

        // Profiles written before snow/WBSGlass keep their theme, legal acceptance and logo;
        // missing fields stay None (snow and tray/notifications default to on, WBSGlass to off).
        std::fs::write(
            &path,
            br#"{"theme":"dark","legal_accepted":"2026-12-27.1"}"#,
        )
        .expect("write legacy prefs");
        let legacy = read_ui_prefs(&path);
        assert_eq!(legacy.theme.as_deref(), Some("dark"));
        assert_eq!(legacy.legal_accepted.as_deref(), Some("2026-12-27.1"));
        assert_eq!(legacy.snow, None);
        assert_eq!(legacy.wbsglass, None);
        assert_eq!(legacy.minimize_to_tray, None);
        assert_eq!(legacy.notifications, None);
        assert_eq!(legacy.translate_provider, None);
        assert_eq!(legacy.translate_auto, None);
        assert_eq!(legacy.translate_folder_id, None);
        assert_eq!(legacy.translate_warned, None);

        // A profile saved by the first HyperGlass build keeps its parameters as `wbsglass`, and
        // saving it back drops the legacy `hyperglass` key.
        std::fs::write(
            &path,
            br#"{"theme":"light","hyperglass":{"on":true,"frost":81}}"#,
        )
        .expect("write legacy hyperglass");
        let migrated = read_ui_prefs(&path).migrated();
        assert_eq!(
            migrated.wbsglass_value(),
            Some(&serde_json::json!({ "on": true, "frost": 81 }))
        );
        assert_eq!(migrated.hyperglass, None);
        write_ui_prefs(&path, &migrated).expect("write migrated");
        let stored = std::fs::read_to_string(&path).expect("read migrated");
        assert!(stored.contains("\"wbsglass\""));
        assert!(!stored.contains("hyperglass"));

        // A damaged WBSGlass value does not reset the rest of the preferences.
        std::fs::write(
            &path,
            br#"{"theme":"light","snow":false,"wbsglass":{"frost":"broken"}}"#,
        )
        .expect("write damaged wbsglass");
        let damaged = read_ui_prefs(&path);
        assert_eq!(damaged.theme.as_deref(), Some("light"));
        assert_eq!(damaged.snow, Some(false));
        assert_eq!(
            damaged.wbsglass,
            Some(serde_json::json!({ "frost": "broken" }))
        );

        std::fs::write(&path, b"{not valid json").expect("corrupt prefs");
        assert_eq!(read_ui_prefs(&path), UiPrefs::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_url_validation_rejects_local_and_non_http_targets() {
        assert!(validate_image_url("https://i.imgur.com/abc.png").is_ok());
        assert!(validate_image_url("http://cdn.example.com/pic.jpg?x=1").is_ok());
        assert!(validate_image_url("https://8.8.8.8/px.gif").is_ok());
        for bad in [
            "file:///C:/Windows/win.ini",
            "ftp://example.com/pic.png",
            "data:image/png;base64,AAAA",
            "javascript:alert(1)",
            "https://user:pass@example.com/pic.png",
            "http://localhost/pic.png",
            "http://mail.localhost/pic.png",
            "http://127.0.0.1/pic.png",
            "http://10.1.2.3/pic.png",
            "http://172.16.0.5/pic.png",
            "http://192.168.1.10/pic.png",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/pic.png",
            "http://0.0.0.0/pic.png",
            "http://[::1]/pic.png",
            "http://[fe80::1]/pic.png",
            "http://[fd00::1]/pic.png",
            "http://[::ffff:192.168.0.1]/pic.png",
            "",
        ] {
            assert!(validate_image_url(bad).is_err(), "must reject {bad}");
        }
    }

    #[test]
    fn private_and_service_ips_are_blocked_for_images() {
        for good in [
            "8.8.8.8",
            "1.1.1.1",
            "93.184.216.34",
            "2606:4700:4700::1111",
            // VPN fake-IP pool: tunneled domains resolve here and must load.
            "198.18.0.1",
            "198.19.255.254",
        ] {
            assert!(
                !is_blocked_ip(good.parse().expect("ip")),
                "must allow {good}"
            );
        }
        for bad in [
            "127.0.0.1",
            "10.0.0.1",
            "172.31.255.255",
            "192.168.0.1",
            "169.254.169.254",
            "100.127.0.1",
            "0.0.0.0",
            "::1",
            "::",
            "fc00::1",
            "fe80::1",
            "::ffff:10.0.0.1",
            "2001:db8::1",
        ] {
            assert!(is_blocked_ip(bad.parse().expect("ip")), "must block {bad}");
        }
    }

    #[test]
    fn image_types_are_detected_from_bytes_and_headers() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0];
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 0];
        let gif = b"GIF89a....";
        let webp = b"RIFF\0\0\0\0WEBP....";
        assert_eq!(sniff_image_mime(&png), Some("image/png"));
        assert_eq!(sniff_image_mime(&jpeg), Some("image/jpeg"));
        assert_eq!(sniff_image_mime(gif), Some("image/gif"));
        assert_eq!(sniff_image_mime(webp), Some("image/webp"));
        assert_eq!(sniff_image_mime(b"<html><script>alert(1)</script>"), None);
        assert_eq!(
            sniff_image_mime(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
            None
        );
        assert_eq!(
            image_mime_from_header("image/jpg; charset=binary"),
            Some("image/jpeg")
        );
        assert_eq!(image_mime_from_header("IMAGE/PNG"), Some("image/png"));
        // SVG is active content and must never pass as an inline picture.
        assert_eq!(image_mime_from_header("image/svg+xml"), None);
        assert_eq!(image_mime_from_header("text/html"), None);
        assert_eq!(
            normalize_inline_image_mime("image/svg+xml", &png),
            Some("image/png"),
            "magic bytes win over a hostile header"
        );
        assert_eq!(
            normalize_inline_image_mime("image/svg+xml", b"<svg/>"),
            None
        );
        let data = image_data_url("image/png", &png);
        assert!(data.starts_with("data:image/png;base64,"));
        assert!(data.ends_with(&BASE64.encode(png)));
    }

    fn arrival(message_id: i64, from_name: &str, account_name: &str) -> ArrivalNotice {
        ArrivalNotice {
            message_id,
            account_id: "acc-1".into(),
            account_email: "user@example.test".into(),
            account_name: account_name.into(),
            account_color: "#b29aff".into(),
            mailbox_id: "mb-inbox".into(),
            from_name: from_name.into(),
            from_email: "sender@example.test".into(),
            subject: "Тема письма".into(),
            snippet: "Короткий текст письма".into(),
            has_attachments: false,
        }
    }

    #[test]
    fn arrival_toasts_respect_notifications_setting_and_dedupe_message_ids() {
        // Notifications disabled → no toast, yet the ids are remembered so the same letters do
        // not pop up as a backlog after notifications are enabled again.
        let mut seen = HashSet::new();
        let disabled = filter_new_arrivals(
            &[arrival(101, "Алиса", "Работа"), arrival(102, "Боб", "")],
            false,
            &mut seen,
        );
        assert!(disabled.is_empty());
        assert!(seen.contains(&101) && seen.contains(&102));
        let enabled_later = filter_new_arrivals(&[arrival(101, "Алиса", "Работа")], true, &mut seen);
        assert!(enabled_later.is_empty());

        // Enabled → one payload per new id; a repeated id (manual + background pass) is skipped.
        let first = filter_new_arrivals(
            &[arrival(103, "Алиса", "Работа"), arrival(103, "Алиса", "Работа")],
            true,
            &mut seen,
        );
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].message_id, 103);
        assert_eq!(first[0].sender, "Алиса");
        assert_eq!(first[0].mailbox, "Работа");
        assert_eq!(first[0].subject, "Тема письма");
        assert_eq!(first[0].mailbox_id, "mb-inbox");
        let repeat = filter_new_arrivals(&[arrival(103, "Алиса", "Работа")], true, &mut seen);
        assert!(repeat.is_empty());

        // Empty sender/account fall back to readable labels; a non-positive id is ignored.
        let fallback = filter_new_arrivals(
            &[arrival(104, "", ""), arrival(0, "Никто", "Ничто")],
            true,
            &mut seen,
        );
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].sender, "sender@example.test");
        assert_eq!(fallback[0].mailbox, "user@example.test");
        assert!(!seen.contains(&0));
    }
}
