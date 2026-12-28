//! WBS Mail desktop shell: Tauri commands over the headless `wbs-mail-sync` engine.
//!
//! On Windows the app runs the persistent engine on IMAP/SMTP with passwords and OAuth tokens in
//! Windows Credential Manager; on Android the same engine stores them encrypted by Android
//! Keystore. A fresh install starts with no accounts and invites the user to connect a mailbox;
//! removing the last mailbox simply returns to that welcome screen. Other platforms without a
//! secret store show the platform note instead of fictional mail.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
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
#[cfg(test)]
use wbs_mail_protocol::MemorySecretStore;
use wbs_mail_protocol::{
    OAuthConfig, OAuthSession, Secret, SharedSecretStore, DEFAULT_LOOPBACK_PORT,
};
use wbs_mail_store::{OutboxItem, Store};
#[cfg(test)]
use wbs_mail_sync::MockBackend;
use wbs_mail_sync::{
    build_account, build_custom_account, Engine, FlushOutboxReport, ImapBackend, SyncError,
    SyncReport,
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

/// Shared application state managed by Tauri.
pub struct AppState {
    /// Persistent account engine. Present on Windows only: secrets live in Credential Manager.
    real_engine: Option<Arc<Engine>>,
    real_support_note: Option<String>,
    oauth: Mutex<Option<OAuthFlow>>,
    oauth_counter: AtomicUsize,
    #[cfg(windows)]
    pending_update: Mutex<Option<PendingUpdate>>,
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

    use super::{err_string, AppHandle, Emitter, IncomingToastPayload, NotificationTapEvent};
    use std::path::{Path, PathBuf};
    use std::time::Duration as StdDuration;
    use tauri::Manager;
    use tauri_winrt_notification::{Duration as ToastDuration, IconCrop, Sound, Toast};
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    pub const TOAST_APP_ID: &str = "ru.wopblockstudio.mail";
    const TOAST_ICON_FILE: &str = "wbs-mail-toast.png";
    const TOAST_ICON_BYTES: &[u8] = include_bytes!("../icons/128x128@2x.png");

    /// Writes the branded postmark PNG and registers the WBS Mail AppUserModelID in HKCU.
    /// Idempotent and per-user only (no administrator rights, no system-wide changes).
    pub fn ensure_identity(data_dir: &Path) -> Result<PathBuf, String> {
        let icon_path = data_dir.join(TOAST_ICON_FILE);
        let needs_write = std::fs::read(&icon_path)
            .map(|bytes| bytes != TOAST_ICON_BYTES)
            .unwrap_or(true);
        if needs_write {
            std::fs::write(&icon_path, TOAST_ICON_BYTES).map_err(err_string)?;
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
                                        if let Some(window) =
                                            activation_app.get_webview_window("main")
                                        {
                                            let _ = window.unminimize();
                                            let _ = window.show();
                                            let _ = window.set_focus();
                                        }
                                        let _ = activation_app.emit(
                                            "mail:notification-tap",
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
        let icon = windows_toast::ensure_identity(&dir)?;
        windows_toast::show(&app, &icon, &payload)
    }
    #[cfg(not(windows))]
    {
        let _ = (&app, &payload);
        Err("системные уведомления рабочего стола пока поддерживаются только в Windows".into())
    }
}

fn err_string<E: std::fmt::Display>(error: E) -> String {
    error.to_string()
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

/// Only the project's own GitHub pages, release downloads, the WBS website and the official
/// app-password pages of the supported mail services may be opened from the UI. Keeps a
/// compromised web view from launching arbitrary URLs via the shell.
fn validate_external_url(url: &str) -> Result<(), String> {
    const ALLOWED: [&str; 2] = [
        "https://github.com/woparh/wbs-mail",
        "https://wopblockstudio.ru",
    ];
    const ALLOWED_EXACT: [&str; 5] = [
        "https://myaccount.google.com/apppasswords",
        "https://id.yandex.ru/security/app-passwords",
        "https://account.mail.ru/user/2-step-auth/passwords/",
        "https://account.apple.com/",
        "https://login.yahoo.com/account/security",
    ];
    let trimmed = url.trim();
    let ok = ALLOWED_EXACT.iter().any(|base| {
        trimmed == *base
            || trimmed.starts_with(&format!("{base}?"))
            || trimmed.starts_with(&format!("{base}#"))
    }) || ALLOWED.iter().any(|base| {
        trimmed == *base
            || trimmed.starts_with(&format!("{base}/"))
            || trimmed.starts_with(&format!("{base}?"))
            || trimmed.starts_with(&format!("{base}#"))
    });
    if ok {
        Ok(())
    } else {
        Err("Эта ссылка не разрешена.".into())
    }
}

/// Opens an allow-listed external page (GitHub repository/releases) in the default browser.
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

#[cfg(not(windows))]
#[tauri::command]
fn check_for_update() -> Result<UpdateInfo, String> {
    Err("Автообновление доступно в Windows-версии. На Android новый APK выкладывается на странице релизов GitHub.".into())
}

/// Loads durable UI preferences from app data (accent, logo, theme, accepted legal revision).
#[tauri::command]
fn load_ui_prefs(app: AppHandle) -> Result<UiPrefs, String> {
    let dir = app.path().app_data_dir().map_err(err_string)?;
    Ok(read_ui_prefs(&dir.join(UI_PREFS_FILE)))
}

/// Atomically saves UI preferences next to the mailbox database.
#[tauri::command]
fn save_ui_prefs(app: AppHandle, prefs: UiPrefs) -> Result<(), String> {
    let dir = app.path().app_data_dir().map_err(err_string)?;
    write_ui_prefs(&dir.join(UI_PREFS_FILE), &prefs)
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

#[cfg(not(windows))]
#[tauri::command]
fn download_update() -> Result<(), String> {
    Err("Автообновление доступно в Windows-версии. На Android скачайте новый APK со страницы релизов GitHub.".into())
}

/// Launches the signed NSIS installer for the previously downloaded update. On Windows the app
/// exits and the new version opens automatically after installation.
#[cfg(windows)]
#[tauri::command]
async fn install_downloaded_update(app: AppHandle) -> Result<(), String> {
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
        .map_err(|error| format!("Не удалось установить обновление: {error}"))
}

#[cfg(not(windows))]
#[tauri::command]
fn install_downloaded_update() -> Result<(), String> {
    Err("Автообновление доступно в Windows-версии. На Android скачайте новый APK со страницы релизов GitHub.".into())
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
/// Falls back to Mica when Acrylic is unavailable (older Windows 10 builds).
#[cfg(windows)]
fn apply_windows_glass(app: &AppHandle, theme: &str) {
    use tauri::Manager;
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let tint = if theme == "light" {
        (232, 236, 250, 150)
    } else {
        (10, 13, 30, 128)
    };
    if window_vibrancy::apply_acrylic(&window, Some(tint)).is_err() {
        let _ = window_vibrancy::apply_mica(&window, Some(theme != "light"));
    }
}

/// Re-tints the native Windows blur when the in-app light/dark theme changes.
#[tauri::command]
fn set_glass_tint(app: AppHandle, theme: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        apply_windows_glass(&app, &theme);
    }
    #[cfg(not(windows))]
    {
        let _ = (&app, &theme);
    }
    Ok(())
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
        match engine.sync_account(&account_id).await {
            Ok(report) => {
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

/// Synchronizes every account sequentially and returns a per-account report.
#[tauri::command]
async fn sync_all(state: State<'_, AppState>) -> Result<Vec<AccountSync>, String> {
    let engine = state.active_engine()?;
    let accounts = engine.list_accounts().map_err(err_string)?;
    let mut results = Vec::with_capacity(accounts.len());
    for overview in accounts {
        let account_id = overview.account.id.clone();
        match engine.sync_account(&account_id).await {
            Ok(report) => results.push(AccountSync {
                account_id,
                ok: true,
                report: Some(report),
                error: None,
            }),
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

// Exports the JNI entry points Tauri's Android runtime looks for; a no-op on desktop.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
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
                if let Err(error) = windows_toast::ensure_identity(&dir) {
                    eprintln!("WBS Mail: не удалось зарегистрировать Windows-уведомления: {error}");
                }
                // Real OS backdrop blur behind the transparent WebView (liquid glass).
                apply_windows_glass(app.handle(), "dark");
            }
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
                real_engine,
                real_support_note,
                oauth: Mutex::new(None),
                oauth_counter: AtomicUsize::new(0),
                #[cfg(windows)]
                pending_update: Mutex::new(None),
            });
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
            read_local_files,
            get_autostart,
            set_autostart,
            open_notification_settings,
            set_glass_tint,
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
            save_ui_prefs
        ])
        .run(tauri::generate_context!())
        .expect("error while running WBS Mail");
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn external_links_allow_official_app_password_pages_only() {
        for url in [
            "https://myaccount.google.com/apppasswords",
            "https://myaccount.google.com/apppasswords?hl=ru",
            "https://id.yandex.ru/security/app-passwords",
            "https://id.yandex.ru/security/app-passwords?from=mail",
            "https://account.mail.ru/user/2-step-auth/passwords/",
            "https://account.apple.com/",
            "https://login.yahoo.com/account/security",
            "https://login.yahoo.com/account/security#external",
        ] {
            assert!(validate_external_url(url).is_ok(), "{url}");
        }
        for url in [
            "http://id.yandex.ru/security/app-passwords",
            "https://id.yandex.ru/security",
            "https://id.yandex.ru/security/app-passwords/extra",
            "https://id.yandex.ru.evil.com/security/app-passwords",
            "https://id.yandex.ru@evil.com/security/app-passwords",
            "https://account.mail.ru/user/2-step-auth/passwords/extra",
            "https://account.mail.ru.evil.com/user/2-step-auth/passwords/",
            "https://account.apple.com",
            "https://account.apple.com.evil.com/",
            "https://account.apple.com/evil",
            "https://login.yahoo.com/account/security-other",
            "https://login.yahoo.com/account",
            "https://example.com/security/app-passwords",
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

        std::fs::write(&path, b"{not valid json").expect("corrupt prefs");
        assert_eq!(read_ui_prefs(&path), UiPrefs::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn external_links_allow_only_the_project_pages() {
        assert!(validate_external_url("https://github.com/woparh/wbs-mail").is_ok());
        assert!(
            validate_external_url("https://github.com/woparh/wbs-mail/releases/latest").is_ok()
        );
        assert!(validate_external_url("https://wopblockstudio.ru").is_ok());
        assert!(validate_external_url("https://myaccount.google.com/apppasswords").is_ok());
        assert!(validate_external_url("https://myaccount.google.com/apppasswords?hl=ru").is_ok());
        assert!(validate_external_url("https://myaccount.google.com/").is_err());
        assert!(
            validate_external_url("https://myaccount.google.com.evil.com/apppasswords").is_err()
        );
        assert!(validate_external_url("https://github.com/woparh/wbs-mail-evil").is_err());
        assert!(validate_external_url("http://github.com/woparh/wbs-mail").is_err());
        assert!(validate_external_url("https://example.com/woparh/wbs-mail").is_err());
        assert!(validate_external_url("file:///C:/Windows/System32/calc.exe").is_err());
    }
}
