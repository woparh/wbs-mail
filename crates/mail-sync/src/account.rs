//! Building persisted [`Account`] records from user input and provider presets.

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use wbs_mail_domain::{Account, AuthKind, ProviderKind, ServerConfig, preset_for};

use crate::error::{SyncError, SyncResult};

/// Deterministic account id derived from the normalized e-mail address.
pub fn account_id_for_email(email: &str) -> String {
    let normalized = email.trim().to_ascii_lowercase();
    let digest = Sha256::digest(normalized.as_bytes());
    let hex: String = digest.iter().take(6).map(|b| format!("{b:02x}")).collect();
    format!("acc_{hex}")
}

fn is_plausible_email(email: &str) -> bool {
    let Some((local, domain)) = email.rsplit_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !email.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Builds an account for a provider preset. Server hosts, ports and logins come from the
/// preset; the secret itself is stored separately through the secret store.
pub fn build_account(
    provider: ProviderKind,
    email: &str,
    display_name: &str,
    auth_kind: AuthKind,
    now: DateTime<Utc>,
) -> SyncResult<Account> {
    let email = email.trim();
    if !is_plausible_email(email) {
        return Err(SyncError::Invalid(
            "укажите корректный адрес электронной почты".into(),
        ));
    }
    let preset = preset_for(provider);
    if !preset.supports(auth_kind) {
        return Err(SyncError::Invalid(format!(
            "{} не поддерживает способ входа «{}»",
            preset.label,
            auth_kind.label()
        )));
    }
    if provider == ProviderKind::Custom && preset.imap.host.is_empty() {
        return Err(SyncError::Invalid(
            "для своей почты укажите адреса IMAP и SMTP серверов".into(),
        ));
    }
    let username = preset.imap_login(email);
    let smtp_login = preset.smtp_login(email);
    let name = display_name.trim();
    let display = if name.is_empty() {
        email.split('@').next().unwrap_or(email).to_string()
    } else {
        name.to_string()
    };
    Ok(Account {
        id: account_id_for_email(email),
        email: email.to_string(),
        display_name: display,
        provider,
        color: provider.suggested_color().to_string(),
        imap: preset.imap.clone(),
        smtp: preset.smtp.clone(),
        smtp_username: (smtp_login != username).then_some(smtp_login),
        username,
        auth_kind,
        created_at: now,
    })
}

fn validate_custom_server(label: &str, server: &ServerConfig) -> SyncResult<ServerConfig> {
    let host = server.host.trim();
    if host.is_empty() {
        return Err(SyncError::Invalid(format!("укажите адрес {label}-сервера")));
    }
    if host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(SyncError::Invalid(format!(
            "адрес {label}-сервера содержит недопустимые символы"
        )));
    }
    if server.port == 0 {
        return Err(SyncError::Invalid(format!(
            "укажите корректный порт {label}-сервера"
        )));
    }
    Ok(ServerConfig::new(host, server.port, server.security))
}

/// Builds an account for a self-hosted mailbox with explicit IMAP and SMTP servers.
///
/// Only presets that allow app-password login (custom mail) are accepted; hosts are trimmed and
/// validated, ports must be non-zero. TLS/STARTTLS comes from the caller-provided configs.
pub fn build_custom_account(
    email: &str,
    display_name: &str,
    auth_kind: AuthKind,
    imap: ServerConfig,
    smtp: ServerConfig,
    now: DateTime<Utc>,
) -> SyncResult<Account> {
    let email = email.trim();
    if !is_plausible_email(email) {
        return Err(SyncError::Invalid(
            "укажите корректный адрес электронной почты".into(),
        ));
    }
    let preset = preset_for(ProviderKind::Custom);
    if !preset.supports(auth_kind) {
        return Err(SyncError::Invalid(format!(
            "{} не поддерживает способ входа «{}»",
            preset.label,
            auth_kind.label()
        )));
    }
    let imap = validate_custom_server("IMAP", &imap)?;
    let smtp = validate_custom_server("SMTP", &smtp)?;
    let name = display_name.trim();
    let display = if name.is_empty() {
        email.split('@').next().unwrap_or(email).to_string()
    } else {
        name.to_string()
    };
    Ok(Account {
        id: account_id_for_email(email),
        email: email.to_string(),
        display_name: display,
        provider: ProviderKind::Custom,
        color: ProviderKind::Custom.suggested_color().to_string(),
        imap,
        smtp,
        username: email.to_string(),
        smtp_username: None,
        auth_kind,
        created_at: now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000, 0).expect("timestamp")
    }

    #[test]
    fn builds_accounts_from_presets() {
        let gmail = build_account(
            ProviderKind::Gmail,
            " User@Gmail.com ",
            "Андрей",
            AuthKind::AppPassword,
            now(),
        )
        .expect("gmail");
        assert_eq!(gmail.email, "User@Gmail.com");
        assert_eq!(gmail.username, "User@Gmail.com");
        assert_eq!(gmail.imap.host, "imap.gmail.com");
        assert_eq!(gmail.smtp.host, "smtp.gmail.com");
        assert!(gmail.id.starts_with("acc_"));
        assert_eq!(gmail.id, account_id_for_email("user@gmail.com"));

        let icloud = build_account(
            ProviderKind::ICloud,
            "john@icloud.com",
            "",
            AuthKind::AppPassword,
            now(),
        )
        .expect("icloud");
        assert_eq!(icloud.username, "john");
        assert_eq!(icloud.smtp_username.as_deref(), Some("john@icloud.com"));
        assert_eq!(icloud.display_name, "john");
    }

    #[test]
    fn rejects_bad_email_and_unsupported_auth() {
        assert!(
            build_account(
                ProviderKind::Gmail,
                "not-an-email",
                "A",
                AuthKind::OAuth2,
                now()
            )
            .is_err()
        );
        assert!(
            build_account(
                ProviderKind::Gmail,
                "a@localhost",
                "A",
                AuthKind::OAuth2,
                now()
            )
            .is_err()
        );
        let outcome = build_account(
            ProviderKind::Outlook,
            "a@outlook.com",
            "A",
            AuthKind::AppPassword,
            now(),
        );
        assert!(matches!(outcome, Err(SyncError::Invalid(_))));
        assert!(
            build_account(
                ProviderKind::ICloud,
                "a@icloud.com",
                "A",
                AuthKind::OAuth2,
                now()
            )
            .is_err()
        );
        assert!(
            build_account(
                ProviderKind::Custom,
                "a@example.org",
                "A",
                AuthKind::AppPassword,
                now()
            )
            .is_err()
        );
        assert!(
            build_account(
                ProviderKind::Custom,
                "a@example.org",
                "A",
                AuthKind::OAuth2,
                now()
            )
            .is_err()
        );
    }

    #[test]
    fn builds_and_validates_custom_server_accounts() {
        use wbs_mail_domain::ConnectionSecurity;

        let imap = ServerConfig::new("  imap.example.org  ", 993, ConnectionSecurity::Tls);
        let smtp = ServerConfig::new("smtp.example.org", 587, ConnectionSecurity::StartTls);
        let account = build_custom_account(
            "  user@example.org ",
            "  Андрей ",
            AuthKind::AppPassword,
            imap,
            smtp,
            now(),
        )
        .expect("custom account");
        assert_eq!(account.email, "user@example.org");
        assert_eq!(account.display_name, "Андрей");
        assert_eq!(account.provider, ProviderKind::Custom);
        assert_eq!(account.imap.host, "imap.example.org");
        assert_eq!(account.imap.port, 993);
        assert_eq!(account.smtp.port, 587);
        assert_eq!(account.smtp.security, ConnectionSecurity::StartTls);
        assert_eq!(account.username, "user@example.org");
        assert!(account.smtp_username.is_none());

        let empty_host = ServerConfig::new(" ", 993, ConnectionSecurity::Tls);
        let valid = ServerConfig::new("smtp.example.org", 465, ConnectionSecurity::Tls);
        assert!(
            build_custom_account(
                "user@example.org",
                "",
                AuthKind::AppPassword,
                empty_host,
                valid.clone(),
                now()
            )
            .is_err()
        );
        let zero_port = ServerConfig::new("imap.example.org", 0, ConnectionSecurity::Tls);
        assert!(
            build_custom_account(
                "user@example.org",
                "",
                AuthKind::AppPassword,
                zero_port,
                valid.clone(),
                now()
            )
            .is_err()
        );
        let bad_host = ServerConfig::new("imap example.org", 993, ConnectionSecurity::Tls);
        assert!(
            build_custom_account(
                "user@example.org",
                "",
                AuthKind::AppPassword,
                bad_host,
                valid.clone(),
                now()
            )
            .is_err()
        );
        assert!(
            build_custom_account(
                "not-an-email",
                "",
                AuthKind::AppPassword,
                ServerConfig::new("imap.example.org", 993, ConnectionSecurity::Tls),
                valid,
                now()
            )
            .is_err()
        );
    }
}
