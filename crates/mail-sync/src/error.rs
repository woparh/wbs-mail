//! Errors returned by the sync engine and mail backends.

use wbs_mail_protocol::ProtocolError;
use wbs_mail_store::StoreError;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("protocol error: {0}")]
    Protocol(ProtocolError),
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("mail server error: {0}")]
    Backend(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error("this action is not available for the folder: {0}")]
    Unsupported(String),
}

pub type SyncResult<T> = Result<T, SyncError>;

impl SyncError {
    /// Transient failures (no connectivity, timeouts): outgoing mail is queued for retry.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network(_) => true,
            Self::Protocol(ProtocolError::Io(_) | ProtocolError::Timeout(_)) => true,
            Self::Protocol(ProtocolError::Smtp(message)) => is_transient_message(message),
            _ => false,
        }
    }

    /// Failures that make further server calls pointless until reconnected/reauthenticated.
    pub fn is_connection_failure(&self) -> bool {
        self.is_transient() || matches!(self, Self::Auth(_))
    }

    pub fn from_protocol(error: ProtocolError) -> Self {
        match error {
            ProtocolError::Auth(message) => Self::Auth(message),
            ProtocolError::Io(_) | ProtocolError::Timeout(_) => Self::Network(error.to_string()),
            ProtocolError::Smtp(ref message) if is_transient_message(message) => {
                Self::Network(error.to_string())
            }
            other => Self::Protocol(other),
        }
    }
}

fn is_transient_message(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "transport",
        "timed out",
        "timeout",
        "connection",
        "temporary",
        "try again",
        "unavailable",
        "dns",
        "resolve",
        "offline",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

impl From<wbs_mail_protocol::ProtocolError> for SyncError {
    fn from(error: ProtocolError) -> Self {
        Self::from_protocol(error)
    }
}
