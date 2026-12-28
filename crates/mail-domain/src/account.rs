//! Accounts, providers, server settings and folder roles.

use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub type AccountId = String;
pub type MailboxId = String;

/// Provider families that WBS Mail knows how to configure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Gmail,
    Yandex,
    VkMail,
    Outlook,
    #[serde(rename = "icloud", alias = "i_cloud")]
    ICloud,
    Yahoo,
    Custom,
}

impl ProviderKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Gmail => "Gmail",
            Self::Yandex => "Яндекс Почта",
            Self::VkMail => "VK Mail / Mail.ru",
            Self::Outlook => "Outlook / Microsoft 365",
            Self::ICloud => "iCloud Mail",
            Self::Yahoo => "Yahoo Mail",
            Self::Custom => "Другая почта (IMAP/SMTP)",
        }
    }

    pub fn suggested_color(self) -> &'static str {
        match self {
            Self::Gmail => "#ff6b5b",
            Self::Yandex => "#f59e0b",
            Self::VkMail => "#22d3ee",
            Self::Outlook => "#6366f1",
            Self::ICloud => "#94a3b8",
            Self::Yahoo => "#a78bfa",
            Self::Custom => "#8b5cf6",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gmail => "gmail",
            Self::Yandex => "yandex",
            Self::VkMail => "vk_mail",
            Self::Outlook => "outlook",
            Self::ICloud => "icloud",
            Self::Yahoo => "yahoo",
            Self::Custom => "custom",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "gmail" => Self::Gmail,
            "yandex" => Self::Yandex,
            "vk_mail" => Self::VkMail,
            "outlook" => Self::Outlook,
            "icloud" | "i_cloud" => Self::ICloud,
            "yahoo" => Self::Yahoo,
            _ => Self::Custom,
        }
    }
}

/// How the account authenticates. Secrets never live in this struct.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthKind {
    /// A provider-issued application password (or a regular password for self-hosted mail).
    #[serde(rename = "app_password")]
    AppPassword,
    /// OAuth 2.0 bearer token via SASL XOAUTH2.
    #[serde(rename = "oauth2")]
    OAuth2,
}

impl AuthKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::AppPassword => "Пароль приложения",
            Self::OAuth2 => "Вход через браузер (OAuth 2.0)",
        }
    }
}

/// Transport security. Plaintext connections are intentionally not representable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionSecurity {
    /// TLS from the first byte (IMAP 993, SMTP 465).
    Tls,
    /// Upgrade a plaintext connection with STARTTLS before authenticating (IMAP 143, SMTP 587).
    StartTls,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub security: ConnectionSecurity,
}

impl ServerConfig {
    pub fn new(host: impl Into<String>, port: u16, security: ConnectionSecurity) -> Self {
        Self {
            host: host.into(),
            port,
            security,
        }
    }
}

/// Everything needed to contact an account except the secret itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: AccountId,
    pub email: String,
    pub display_name: String,
    pub provider: ProviderKind,
    pub color: String,
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
    pub username: String,
    /// Some providers (iCloud) use a different SMTP login than the IMAP login.
    pub smtp_username: Option<String>,
    pub auth_kind: AuthKind,
    pub created_at: DateTime<Utc>,
}

impl Account {
    pub fn smtp_login(&self) -> &str {
        self.smtp_username.as_deref().unwrap_or(&self.username)
    }
}

/// Canonical folder roles, used for the unified inbox and for archive/trash actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderRole {
    Inbox,
    Sent,
    Drafts,
    Trash,
    Junk,
    Archive,
    All,
    Flagged,
    Other,
}

impl FolderRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Sent => "sent",
            Self::Drafts => "drafts",
            Self::Trash => "trash",
            Self::Junk => "junk",
            Self::Archive => "archive",
            Self::All => "all",
            Self::Flagged => "flagged",
            Self::Other => "other",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "inbox" => Self::Inbox,
            "sent" => Self::Sent,
            "drafts" => Self::Drafts,
            "trash" => Self::Trash,
            "junk" => Self::Junk,
            "archive" => Self::Archive,
            "all" => Self::All,
            "flagged" => Self::Flagged,
            _ => Self::Other,
        }
    }

    /// Best-effort role detection from RFC 6154 special-use attributes and common names.
    pub fn detect(name: &str, attributes: &[String]) -> Self {
        for attr in attributes {
            let a = attr.trim_start_matches('\\').to_ascii_lowercase();
            let role = match a.as_str() {
                "inbox" => Some(Self::Inbox),
                "sent" => Some(Self::Sent),
                "drafts" => Some(Self::Drafts),
                "trash" => Some(Self::Trash),
                "junk" | "spam" => Some(Self::Junk),
                "archive" => Some(Self::Archive),
                "all" => Some(Self::All),
                "flagged" => Some(Self::Flagged),
                _ => None,
            };
            if let Some(role) = role {
                return role;
            }
        }
        let lower = name.trim().to_lowercase();
        let leaf = lower.rsplit(['/', '.']).next().unwrap_or(lower.as_str());
        match leaf {
            "inbox" => Self::Inbox,
            "sent"
            | "sent mail"
            | "sent items"
            | "sent messages"
            | "отправленные"
            | "отправлено" => Self::Sent,
            "drafts" | "draft" | "черновики" => Self::Drafts,
            "trash" | "bin" | "deleted" | "deleted items" | "deleted messages" | "корзина"
            | "удалённые" | "удаленные" => Self::Trash,
            "junk" | "spam" | "junk e-mail" | "спам" | "нежелательная почта" => {
                Self::Junk
            }
            "archive" | "archives" | "архив" => Self::Archive,
            "all mail" | "all" | "вся почта" => Self::All,
            "starred" | "flagged" | "помеченные" | "избранное" => Self::Flagged,
            _ => Self::Other,
        }
    }
}

/// A mailbox known locally for an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mailbox {
    pub id: MailboxId,
    pub account_id: AccountId,
    pub name: String,
    pub role: FolderRole,
    pub unread_count: u32,
    pub total_count: u32,
    pub uidvalidity: Option<u32>,
    pub uidnext: Option<u32>,
    pub highest_modseq: Option<u64>,
    pub last_synced_at: Option<DateTime<Utc>>,
}

/// Static knowledge about a provider (server presets and setup hints).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderPreset {
    pub kind: ProviderKind,
    pub label: String,
    pub domains: Vec<String>,
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
    pub auth_modes: Vec<AuthKind>,
    /// Some providers use the local part of the address as the IMAP login (iCloud).
    pub imap_login_full_email: bool,
    pub smtp_login_full_email: bool,
    pub notes_ru: String,
    pub oauth_provider: Option<OAuthProviderKind>,
}

impl ProviderPreset {
    pub fn supports(&self, auth: AuthKind) -> bool {
        self.auth_modes.contains(&auth)
    }

    pub fn imap_login(&self, email: &str) -> String {
        if self.imap_login_full_email {
            email.to_string()
        } else {
            email
                .split_once('@')
                .map(|(local, _)| local.to_string())
                .unwrap_or_else(|| email.to_string())
        }
    }

    pub fn smtp_login(&self, email: &str) -> String {
        if self.smtp_login_full_email {
            email.to_string()
        } else {
            email
                .split_once('@')
                .map(|(local, _)| local.to_string())
                .unwrap_or_else(|| email.to_string())
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OAuthProviderKind {
    Google,
    Yandex,
    VkMail,
    Microsoft,
}

impl OAuthProviderKind {
    pub fn env_client_id(self) -> &'static str {
        match self {
            Self::Google => "WBSMAIL_GOOGLE_CLIENT_ID",
            Self::Yandex => "WBSMAIL_YANDEX_CLIENT_ID",
            Self::VkMail => "WBSMAIL_VK_CLIENT_ID",
            Self::Microsoft => "WBSMAIL_MICROSOFT_CLIENT_ID",
        }
    }

    pub fn env_client_secret(self) -> &'static str {
        match self {
            Self::Google => "WBSMAIL_GOOGLE_CLIENT_SECRET",
            Self::Yandex => "WBSMAIL_YANDEX_CLIENT_SECRET",
            Self::VkMail => "WBSMAIL_VK_CLIENT_SECRET",
            Self::Microsoft => "WBSMAIL_MICROSOFT_CLIENT_SECRET",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Yandex => "Яндекс",
            Self::VkMail => "VK Mail / Mail.ru",
            Self::Microsoft => "Microsoft",
        }
    }
}

static PRESETS: LazyLock<Vec<ProviderPreset>> = LazyLock::new(|| {
    vec![
        ProviderPreset {
            kind: ProviderKind::Gmail,
            label: "Gmail".to_string(),
            domains: vec!["gmail.com".into(), "googlemail.com".into()],
            imap: ServerConfig::new("imap.gmail.com", 993, ConnectionSecurity::Tls),
            smtp: ServerConfig::new("smtp.gmail.com", 465, ConnectionSecurity::Tls),
            auth_modes: vec![AuthKind::OAuth2, AuthKind::AppPassword],
            imap_login_full_email: true,
            smtp_login_full_email: true,
            notes_ru: "Gmail принимает OAuth 2.0 (нужен зарегистрированный клиент Google) или пароль приложения из 16 букв при включённой двухэтапной аутентификации. Включите IMAP: Gmail → Настройки → Пересылка и POP/IMAP. Обычный пароль Google не подходит; пробелы в пароле приложения можно не убирать.".to_string(),
            oauth_provider: Some(OAuthProviderKind::Google),
        },
        ProviderPreset {
            kind: ProviderKind::Yandex,
            label: "Яндекс Почта".to_string(),
            domains: vec!["yandex.ru".into(), "ya.ru".into(), "yandex.com".into(), "yandex.by".into(), "yandex.kz".into(), "yandex.ua".into()],
            imap: ServerConfig::new("imap.yandex.ru", 993, ConnectionSecurity::Tls),
            smtp: ServerConfig::new("smtp.yandex.ru", 465, ConnectionSecurity::Tls),
            auth_modes: vec![AuthKind::AppPassword, AuthKind::OAuth2],
            imap_login_full_email: true,
            smtp_login_full_email: true,
            notes_ru: "В Яндекс Почте включите доступ по IMAP («Почтовые программы» → «С сервера imap.yandex.ru по протоколу IMAP» и «Пароли приложений и OAuth-токены»), затем создайте пароль приложения или войдите через OAuth.".to_string(),
            oauth_provider: Some(OAuthProviderKind::Yandex),
        },
        ProviderPreset {
            kind: ProviderKind::VkMail,
            label: "VK Mail / Mail.ru".to_string(),
            domains: vec!["mail.ru".into(), "inbox.ru".into(), "bk.ru".into(), "list.ru".into(), "internet.ru".into(), "vk.com".into(), "vk.ru".into()],
            imap: ServerConfig::new("imap.mail.ru", 993, ConnectionSecurity::Tls),
            smtp: ServerConfig::new("smtp.mail.ru", 465, ConnectionSecurity::Tls),
            auth_modes: vec![AuthKind::AppPassword, AuthKind::OAuth2],
            imap_login_full_email: true,
            smtp_login_full_email: true,
            notes_ru: "Для VK Mail / Mail.ru создайте пароль для внешнего приложения в настройках безопасности аккаунта (Настройки → Все настройки → Безопасность → Пароли для внешних приложений). OAuth Mail требует зарегистрированное приложение VK ID.".to_string(),
            oauth_provider: Some(OAuthProviderKind::VkMail),
        },
        ProviderPreset {
            kind: ProviderKind::Outlook,
            label: "Outlook / Microsoft 365".to_string(),
            domains: vec!["outlook.com".into(), "hotmail.com".into(), "live.com".into(), "msn.com".into(), "outlook.office365.com".into()],
            imap: ServerConfig::new("outlook.office365.com", 993, ConnectionSecurity::Tls),
            smtp: ServerConfig::new("smtp-mail.outlook.com", 587, ConnectionSecurity::StartTls),
            auth_modes: vec![AuthKind::OAuth2],
            imap_login_full_email: true,
            smtp_login_full_email: true,
            notes_ru: "Outlook.com и Microsoft 365 не принимают обычный пароль для IMAP/SMTP — нужен OAuth 2.0 (зарегистрированное приложение Microsoft Entra). В Outlook.com также включите IMAP в «Пересылка и IMAP».".to_string(),
            oauth_provider: Some(OAuthProviderKind::Microsoft),
        },
        ProviderPreset {
            kind: ProviderKind::ICloud,
            label: "iCloud Mail".to_string(),
            domains: vec!["icloud.com".into(), "me.com".into(), "mac.com".into()],
            imap: ServerConfig::new("imap.mail.me.com", 993, ConnectionSecurity::Tls),
            smtp: ServerConfig::new("smtp.mail.me.com", 587, ConnectionSecurity::StartTls),
            auth_modes: vec![AuthKind::AppPassword],
            imap_login_full_email: false,
            smtp_login_full_email: true,
            notes_ru: "Apple требует пароль приложения: создайте его в Apple ID → Вход и безопасность → Пароли приложений. Для IMAP логин — часть адреса до @, для SMTP — полный адрес.".to_string(),
            oauth_provider: None,
        },
        ProviderPreset {
            kind: ProviderKind::Yahoo,
            label: "Yahoo Mail".to_string(),
            domains: vec!["yahoo.com".into(), "ymail.com".into()],
            imap: ServerConfig::new("imap.mail.yahoo.com", 993, ConnectionSecurity::Tls),
            smtp: ServerConfig::new("smtp.mail.yahoo.com", 465, ConnectionSecurity::Tls),
            auth_modes: vec![AuthKind::AppPassword],
            imap_login_full_email: true,
            smtp_login_full_email: true,
            notes_ru: "Yahoo требует пароль приложения из настроек безопасности аккаунта.".to_string(),
            oauth_provider: None,
        },
        ProviderPreset {
            kind: ProviderKind::Custom,
            label: "Другая почта (IMAP/SMTP)".to_string(),
            domains: vec![],
            imap: ServerConfig::new("", 993, ConnectionSecurity::Tls),
            smtp: ServerConfig::new("", 587, ConnectionSecurity::StartTls),
            auth_modes: vec![AuthKind::AppPassword],
            imap_login_full_email: true,
            smtp_login_full_email: true,
            notes_ru: "Укажите серверы IMAP и SMTP вручную. Поддерживаются TLS с первого байта (993/465) и STARTTLS (143/587); незашифрованные соединения отклоняются.".to_string(),
            oauth_provider: None,
        },
    ]
});

pub fn all_presets() -> &'static [ProviderPreset] {
    PRESETS.as_slice()
}

/// Finds a provider preset by the email address's domain.
pub fn preset_for_email(email: &str) -> &'static ProviderPreset {
    let domain = email
        .rsplit_once('@')
        .map(|(_, d)| d.trim().trim_end_matches('.').to_ascii_lowercase())
        .unwrap_or_default();
    PRESETS
        .iter()
        .find(|p| p.domains.iter().any(|d| d == &domain))
        .unwrap_or_else(|| PRESETS.last().expect("custom preset is always present"))
}

pub fn preset_for(kind: ProviderKind) -> &'static ProviderPreset {
    PRESETS
        .iter()
        .find(|p| p.kind == kind)
        .unwrap_or_else(|| PRESETS.last().expect("custom preset is always present"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_providers_by_domain_case_insensitively() {
        assert_eq!(preset_for_email("a@gmail.com").kind, ProviderKind::Gmail);
        assert_eq!(preset_for_email("A@YANDEX.RU").kind, ProviderKind::Yandex);
        assert_eq!(preset_for_email("x@bk.ru").kind, ProviderKind::VkMail);
        assert_eq!(
            preset_for_email("x@outlook.com").kind,
            ProviderKind::Outlook
        );
        assert_eq!(preset_for_email("x@icloud.com").kind, ProviderKind::ICloud);
    }

    #[test]
    fn unknown_domain_falls_back_to_custom() {
        let p = preset_for_email("user@example.org");
        assert_eq!(p.kind, ProviderKind::Custom);
        assert!(p.supports(AuthKind::AppPassword));
    }

    #[test]
    fn icloud_uses_short_imap_login_and_full_smtp_login() {
        let p = preset_for(ProviderKind::ICloud);
        assert_eq!(p.imap_login("john@icloud.com"), "john");
        assert_eq!(p.smtp_login("john@icloud.com"), "john@icloud.com");
    }

    #[test]
    fn wire_names_match_the_ui_contract() {
        assert_eq!(
            serde_json::to_string(&ProviderKind::ICloud).expect("serialize"),
            "\"icloud\""
        );
        assert_eq!(
            serde_json::from_str::<ProviderKind>("\"i_cloud\"").expect("legacy alias"),
            ProviderKind::ICloud
        );
        assert_eq!(
            serde_json::to_string(&ProviderKind::VkMail).expect("serialize"),
            "\"vk_mail\""
        );
        assert_eq!(
            serde_json::to_string(&AuthKind::AppPassword).expect("serialize"),
            "\"app_password\""
        );
        assert_eq!(
            serde_json::to_string(&AuthKind::OAuth2).expect("serialize"),
            "\"oauth2\""
        );
        assert_eq!(ProviderKind::ICloud.as_str(), "icloud");
        assert_eq!(ProviderKind::parse("i_cloud"), ProviderKind::ICloud);
    }

    #[test]
    fn detects_folder_roles_from_attributes_and_names() {
        assert_eq!(FolderRole::detect("INBOX", &[]), FolderRole::Inbox);
        assert_eq!(
            FolderRole::detect("[Gmail]/Отправленные", &[]),
            FolderRole::Sent
        );
        assert_eq!(
            FolderRole::detect("Weird", &[r"\Trash".into()]),
            FolderRole::Trash
        );
        assert_eq!(FolderRole::detect("Вся почта", &[]), FolderRole::All);
        assert_eq!(FolderRole::detect("Projects", &[]), FolderRole::Other);
    }
}
