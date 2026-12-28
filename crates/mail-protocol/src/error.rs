//! Error type shared by all protocol clients.

/// Errors returned by the protocol crate.
///
/// Messages must never contain secrets (passwords, tokens, raw auth payloads).
#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("configuration error: {0}")]
    Config(String),
    #[error("TLS error: {0}")]
    Tls(String),
    #[error("IMAP error: {0}")]
    Imap(String),
    #[error("SMTP error: {0}")]
    Smtp(String),
    #[error("OAuth error: {0}")]
    OAuth(String),
    #[error("MIME error: {0}")]
    Mime(String),
    #[error("secret store error: {0}")]
    Secret(String),
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("operation timed out: {0}")]
    Timeout(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type ProtocolResult<T> = Result<T, ProtocolError>;

impl ProtocolError {
    /// Short machine-readable kind for the UI layer.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Config(_) => "config",
            Self::Tls(_) => "tls",
            Self::Imap(_) => "imap",
            Self::Smtp(_) => "smtp",
            Self::OAuth(_) => "oauth",
            Self::Mime(_) => "mime",
            Self::Secret(_) => "secret",
            Self::Auth(_) => "auth",
            Self::Timeout(_) => "timeout",
            Self::Io(_) => "io",
        }
    }
}
