//! Mail protocols and provider integration for WBS Mail.
//!
//! - [`mime`]: parse RFC 5322/MIME messages and build outgoing MIME safely;
//! - [`imap`]: TLS-only IMAP client with system flags, moves, lazy `BODY.PEEK[]` fetches;
//! - [`smtp`]: TLS-only SMTP submission (PLAIN/LOGIN or XOAUTH2);
//! - [`oauth`]: authorization-code flow with PKCE over a loopback redirect;
//! - [`secret`]: redacted, zeroized secrets and the `SecretStore` abstraction.

pub mod error;
pub mod imap;
pub mod mime;
pub mod oauth;
pub mod secret;
pub mod smtp;

pub use error::{ProtocolError, ProtocolResult};
pub use imap::{
    FetchedRaw, FlagUpdate, ImapClient, ImapCredentials, RemoteMailbox, SelectedMailbox,
};
pub use mime::{build_outgoing_mime, html_to_text, make_snippet, parse_message};
pub use oauth::{
    DEFAULT_LOOPBACK_PORT, OAuthConfig, OAuthEndpoints, OAuthSession, OAuthTokens, endpoints,
    refresh_oauth_tokens,
};
#[cfg(all(feature = "keyring", windows))]
pub use secret::KeyringSecretStore;
pub use secret::{MemorySecretStore, Secret, SecretStore, SharedSecretStore, account_secret_key};
pub use smtp::{SmtpCredentials, send_raw_message};
