//! SMTP submission over TLS (implicit TLS on 465 or mandatory STARTTLS on 587) using `lettre`.
//!
//! Passwords use `AUTH PLAIN`/`LOGIN`; OAuth accounts use `AUTH XOAUTH2` with the access token
//! as the credential secret. Plaintext connections are not representable.

use std::time::Duration;

use lettre::address::Envelope;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};
use wbs_mail_domain::{ConnectionSecurity, ServerConfig};

use crate::error::{ProtocolError, ProtocolResult};
use crate::secret::Secret;

const SEND_TIMEOUT: Duration = Duration::from_secs(90);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

/// Credentials for SMTP submission.
#[derive(Debug, Clone)]
pub struct SmtpCredentials {
    pub username: String,
    /// Password / app password, or OAuth 2.0 access token when `oauth` is true.
    pub secret: Secret,
    pub oauth: bool,
}

/// Sends a raw RFC 5322 message through the account's SMTP server.
///
/// `envelope_from` is the sender address used in `MAIL FROM`; `recipients` are all envelope
/// recipients (To + Cc + Bcc). Returns the list of accepted recipients.
pub async fn send_raw_message(
    server: &ServerConfig,
    credentials: &SmtpCredentials,
    envelope_from: &str,
    recipients: &[String],
    raw: &[u8],
) -> ProtocolResult<Vec<String>> {
    let host = server.host.trim();
    if host.is_empty() {
        return Err(ProtocolError::Config("SMTP server host is empty".into()));
    }
    if host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ProtocolError::Config(
            "SMTP server host contains invalid characters".into(),
        ));
    }
    if server.port == 0 {
        return Err(ProtocolError::Config("SMTP server port is zero".into()));
    }
    if recipients.is_empty() {
        return Err(ProtocolError::Config(
            "no recipients for SMTP envelope".into(),
        ));
    }

    let from = envelope_from
        .parse::<lettre::Address>()
        .map_err(|e| ProtocolError::Config(format!("invalid sender address: {e}")))?;
    let mut to = Vec::with_capacity(recipients.len());
    for recipient in recipients {
        let parsed = recipient
            .parse::<lettre::Address>()
            .map_err(|e| ProtocolError::Smtp(format!("invalid recipient address: {e}")))?;
        to.push(parsed);
    }
    let envelope = Envelope::new(Some(from), to)
        .map_err(|e| ProtocolError::Smtp(format!("invalid SMTP envelope: {e}")))?;

    let builder = match server.security {
        ConnectionSecurity::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(host),
        ConnectionSecurity::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host),
    }
    .map_err(|e| ProtocolError::Smtp(format!("cannot configure SMTP transport: {e}")))?;

    let mechanisms = if credentials.oauth {
        // lettre's default mechanism list excludes XOAUTH2; it must be requested explicitly.
        vec![Mechanism::Xoauth2]
    } else {
        vec![Mechanism::Plain, Mechanism::Login]
    };

    let transport = builder
        .port(server.port)
        .timeout(Some(COMMAND_TIMEOUT))
        .credentials(Credentials::new(
            credentials.username.clone(),
            credentials.secret.expose().to_string(),
        ))
        .authentication(mechanisms)
        .build::<Tokio1Executor>();

    let response =
        match tokio::time::timeout(SEND_TIMEOUT, transport.send_raw(&envelope, raw)).await {
            Ok(Ok(response)) => response,
            Ok(Err(e)) => return Err(ProtocolError::Smtp(format!("SMTP send failed: {e}"))),
            Err(_) => return Err(ProtocolError::Timeout("SMTP send timed out".into())),
        };
    if !response.is_positive() {
        return Err(ProtocolError::Smtp(format!(
            "SMTP server rejected the message: {}",
            response.message().collect::<Vec<_>>().join(" ")
        )));
    }

    Ok(recipients.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_empty_recipients_and_bad_addresses_before_connecting() {
        let server = ServerConfig::new("smtp.example.org", 465, ConnectionSecurity::Tls);
        let creds = SmtpCredentials {
            username: "u@example.org".into(),
            secret: Secret::new("pw"),
            oauth: false,
        };
        let err = send_raw_message(
            &server,
            &creds,
            "u@example.org",
            &[],
            b"Subject: x\r\n\r\nhi",
        )
        .await
        .expect_err("no recipients");
        assert!(matches!(err, ProtocolError::Config(_)));

        let err = send_raw_message(
            &server,
            &creds,
            "u@example.org",
            &["not an address".to_string()],
            b"Subject: x\r\n\r\nhi",
        )
        .await
        .expect_err("bad recipient");
        assert!(matches!(err, ProtocolError::Smtp(_)));

        let err = send_raw_message(&server, &creds, "bad", &["a@example.org".to_string()], b"x")
            .await
            .expect_err("bad sender");
        assert!(matches!(err, ProtocolError::Config(_)));
    }

    #[tokio::test]
    async fn rejects_empty_host_and_zero_port() {
        let creds = SmtpCredentials {
            username: "u@example.org".into(),
            secret: Secret::new("pw"),
            oauth: true,
        };
        let empty = ServerConfig::new("", 465, ConnectionSecurity::Tls);
        let recipients = vec!["a@example.org".to_string()];
        let err = send_raw_message(&empty, &creds, "u@example.org", &recipients, b"x")
            .await
            .expect_err("empty host");
        assert!(matches!(err, ProtocolError::Config(_)));
        let zero = ServerConfig::new("smtp.example.org", 0, ConnectionSecurity::StartTls);
        let err = send_raw_message(&zero, &creds, "u@example.org", &recipients, b"x")
            .await
            .expect_err("zero port");
        assert!(matches!(err, ProtocolError::Config(_)));
    }
}
