//! IMAP client over TLS (implicit TLS on 993 or STARTTLS on 143) using `async-imap`.
//!
//! Security properties:
//! - every connection is encrypted before any credential is sent; there is no plaintext mode;
//! - certificate verification uses the Mozilla root set (`webpki-roots`) with rustls + ring;
//! - bodies are fetched with `BODY.PEEK[]` so downloading a message never marks it as read;
//! - passwords and OAuth tokens are taken by reference from [`Secret`] and never logged.

use std::fmt::{self, Debug};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_imap::Authenticator;
use async_imap::Client;
use async_imap::Session;
use async_imap::types::{Fetch, Name, Uid};
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use wbs_mail_domain::{ConnectionSecurity, FolderRole, MessageFlags, RawFlags, ServerConfig};

use crate::error::{ProtocolError, ProtocolResult};
use crate::secret::Secret;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);

/// Credentials for IMAP authentication.
#[derive(Debug, Clone)]
pub struct ImapCredentials {
    pub username: String,
    /// Password / app password for `LOGIN`, or OAuth 2.0 access token for `XOAUTH2`.
    pub secret: Secret,
    /// When true, authenticate with SASL XOAUTH2 instead of LOGIN.
    pub oauth: bool,
}

/// A mailbox reported by IMAP `LIST`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteMailbox {
    pub name: String,
    pub role: FolderRole,
    pub delimiter: Option<String>,
}

/// Result of SELECT for a mailbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedMailbox {
    pub exists: u32,
    pub uidvalidity: u32,
    pub uidnext: Option<u32>,
    pub highest_modseq: Option<u64>,
}

/// Flags of one message as reported by the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagUpdate {
    pub uid: u32,
    pub flags: MessageFlags,
    pub modseq: Option<u64>,
}

/// Raw bytes fetched for one UID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedRaw {
    pub uid: u32,
    pub flags: MessageFlags,
    pub modseq: Option<u64>,
    /// `RFC822.SIZE` if the server included it.
    pub size: Option<u32>,
    /// `INTERNALDATE` converted to UTC if the server included it.
    pub internal_date: Option<DateTime<Utc>>,
    /// `BODY[HEADER]` or full `BODY[]` bytes.
    pub raw: Vec<u8>,
}

type TlsClientStream = TlsStream<TcpStream>;

#[allow(deprecated)] // ring's default provider is the reviewed, non-experimental choice for this client
fn tls_config() -> Arc<rustls::ClientConfig> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("ring crypto provider supports the default TLS versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

fn validate_server(server: &ServerConfig) -> ProtocolResult<()> {
    let host = server.host.trim();
    if host.is_empty() {
        return Err(ProtocolError::Config("IMAP server host is empty".into()));
    }
    if host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ProtocolError::Config(
            "IMAP server host contains invalid characters".into(),
        ));
    }
    if server.port == 0 {
        return Err(ProtocolError::Config("IMAP server port is zero".into()));
    }
    Ok(())
}

async fn with_timeout<F: std::future::Future>(label: &str, future: F) -> ProtocolResult<F::Output> {
    match tokio::time::timeout(COMMAND_TIMEOUT, future).await {
        Ok(value) => Ok(value),
        Err(_) => Err(ProtocolError::Timeout(format!("IMAP {label} timed out"))),
    }
}

async fn tls_handshake(host: &str, tcp: TcpStream) -> ProtocolResult<TlsClientStream> {
    let server_name = rustls::pki_types::ServerName::try_from(host.trim().to_string())
        .map_err(|e| ProtocolError::Tls(format!("invalid TLS server name: {e}")))?;
    let connector = TlsConnector::from(tls_config());
    match with_timeout("TLS handshake", connector.connect(server_name, tcp)).await? {
        Ok(stream) => Ok(stream),
        Err(e) => Err(ProtocolError::Tls(format!("TLS handshake failed: {e}"))),
    }
}

async fn read_greeting(client: &mut Client<TlsClientStream>) -> ProtocolResult<()> {
    match with_timeout("greeting", client.read_response()).await? {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(ProtocolError::Imap(
            "server closed the connection before greeting".into(),
        )),
        Err(e) => Err(ProtocolError::Io(e)),
    }
}

fn map_imap(context: &str, error: async_imap::error::Error) -> ProtocolError {
    match error {
        async_imap::error::Error::Io(e) => ProtocolError::Io(e),
        other => ProtocolError::Imap(format!("{context}: {other}")),
    }
}

/// SASL XOAUTH2 authenticator (Google / Microsoft / Yandex / Mail.ru).
///
/// Initial client response: `user=<email>\x01auth=Bearer <token>\x01\x01`.
/// If the server sends an error challenge, the client answers with an empty line so the
/// server can finish with a tagged NO (handled by async-imap as an `Error::No`).
struct XOAuth2 {
    user: String,
    token: String,
    first: bool,
}

impl Drop for XOAuth2 {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.token.zeroize();
    }
}

impl Authenticator for XOAuth2 {
    type Response = Vec<u8>;

    fn process(&mut self, _challenge: &[u8]) -> Self::Response {
        if self.first {
            self.first = false;
            format!("user={}\x01auth=Bearer {}\x01\x01", self.user, self.token).into_bytes()
        } else {
            Vec::new()
        }
    }
}

/// Authenticated IMAP session over TLS.
pub struct ImapClient {
    session: Session<TlsClientStream>,
}

impl Debug for ImapClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ImapClient(***)")
    }
}

impl ImapClient {
    /// Connects and authenticates. Supports implicit TLS (993) and STARTTLS (143).
    pub async fn connect(
        server: &ServerConfig,
        credentials: &ImapCredentials,
    ) -> ProtocolResult<Self> {
        validate_server(server)?;
        let host = server.host.trim().to_string();
        let address = format!("{host}:{}", server.port);
        let tcp = match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&address)).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(e)) => return Err(ProtocolError::Io(e)),
            Err(_) => {
                return Err(ProtocolError::Timeout(format!(
                    "IMAP connect to {address} timed out"
                )));
            }
        };
        let _ = tcp.set_nodelay(true);

        let client = match server.security {
            ConnectionSecurity::Tls => {
                let tls = tls_handshake(&host, tcp).await?;
                let mut client = Client::new(tls);
                read_greeting(&mut client).await?;
                client
            }
            ConnectionSecurity::StartTls => {
                let mut plain = Client::new(tcp);
                read_greeting_plain(&mut plain).await?;
                with_timeout("STARTTLS", plain.run_command_and_check_ok("STARTTLS", None))
                    .await?
                    .map_err(|e| map_imap("STARTTLS", e))?;
                let tcp = plain.into_inner();
                let tls = tls_handshake(&host, tcp).await?;
                // RFC 3501: there is no server greeting after a successful STARTTLS.
                Client::new(tls)
            }
        };

        let session = if credentials.oauth {
            let authenticator = XOAuth2 {
                user: credentials.username.clone(),
                token: credentials.secret.expose().to_string(),
                first: true,
            };
            with_timeout(
                "authenticate",
                client.authenticate("XOAUTH2", authenticator),
            )
            .await?
            .map_err(|(e, _)| {
                ProtocolError::Auth(format!("IMAP XOAUTH2 authentication failed: {e}"))
            })?
        } else {
            with_timeout(
                "login",
                client.login(&credentials.username, credentials.secret.expose()),
            )
            .await?
            .map_err(|(e, _)| ProtocolError::Auth(format!("IMAP login failed: {e}")))?
        };
        Ok(Self { session })
    }

    /// Lists selectable mailboxes and detects their canonical roles.
    pub async fn list_mailboxes(&mut self) -> ProtocolResult<Vec<RemoteMailbox>> {
        let names: Vec<Name> = {
            let stream = with_timeout("LIST", self.session.list(Some(""), Some("*")))
                .await?
                .map_err(|e| map_imap("LIST", e))?;
            with_timeout("LIST collect", stream.try_collect())
                .await?
                .map_err(|e| map_imap("LIST", e))?
        };
        let mut out = Vec::with_capacity(names.len());
        for name in &names {
            let attrs: Vec<String> = name.attributes().iter().map(|a| format!("{a:?}")).collect();
            if attrs.iter().any(|a| a == "NoSelect" || a == "NonExistent") {
                continue;
            }
            let mailbox_name = name.name().to_string();
            if mailbox_name.is_empty() {
                continue;
            }
            let role = FolderRole::detect(&mailbox_name, &attrs);
            out.push(RemoteMailbox {
                name: mailbox_name,
                role,
                delimiter: name.delimiter().map(str::to_string),
            });
        }
        Ok(out)
    }

    /// Selects a mailbox (read-write) and returns its UID state.
    pub async fn select(&mut self, mailbox: &str) -> ProtocolResult<SelectedMailbox> {
        let mbox = with_timeout("SELECT", self.session.select(mailbox))
            .await?
            .map_err(|e| map_imap("SELECT", e))?;
        let uidvalidity = mbox.uid_validity.ok_or_else(|| {
            ProtocolError::Imap(format!("mailbox {mailbox:?} has no UIDVALIDITY"))
        })?;
        Ok(SelectedMailbox {
            exists: mbox.exists,
            uidvalidity,
            uidnext: mbox.uid_next,
            highest_modseq: mbox.highest_modseq,
        })
    }

    /// Returns every UID in the selected mailbox, ascending.
    pub async fn uid_search_all(&mut self) -> ProtocolResult<Vec<u32>> {
        let set = with_timeout("UID SEARCH", self.session.uid_search("ALL"))
            .await?
            .map_err(|e| map_imap("UID SEARCH ALL", e))?;
        let mut uids: Vec<u32> = set.into_iter().collect();
        uids.sort_unstable();
        Ok(uids)
    }

    /// Fetches flags for all messages in the selected mailbox (`UID FETCH 1:* (UID FLAGS)`).
    pub async fn fetch_all_flags(&mut self) -> ProtocolResult<Vec<FlagUpdate>> {
        let fetches: Vec<Fetch> = {
            let stream = with_timeout(
                "UID FETCH flags",
                self.session.uid_fetch("1:*", "(UID FLAGS)"),
            )
            .await?
            .map_err(|e| map_imap("UID FETCH flags", e))?;
            with_timeout("UID FETCH flags collect", stream.try_collect())
                .await?
                .map_err(|e| map_imap("UID FETCH flags", e))?
        };
        let mut out = Vec::with_capacity(fetches.len());
        for fetch in &fetches {
            if let Some(uid) = fetch.uid {
                out.push(FlagUpdate {
                    uid,
                    flags: fetch_flags(fetch),
                    modseq: fetch.modseq,
                });
            }
        }
        Ok(out)
    }

    /// Fetches headers (`BODY.PEEK[HEADER]`) for the given UIDs. Never changes flags.
    pub async fn fetch_headers(&mut self, uids: &[u32]) -> ProtocolResult<Vec<FetchedRaw>> {
        self.fetch_raw(
            uids,
            "(UID FLAGS RFC822.SIZE INTERNALDATE BODY.PEEK[HEADER])",
            false,
        )
        .await
    }

    /// Fetches full messages (`BODY.PEEK[]`) for the given UIDs. Never marks messages as read.
    pub async fn fetch_bodies(&mut self, uids: &[u32]) -> ProtocolResult<Vec<FetchedRaw>> {
        self.fetch_raw(
            uids,
            "(UID FLAGS RFC822.SIZE INTERNALDATE BODY.PEEK[])",
            true,
        )
        .await
    }

    async fn fetch_raw(
        &mut self,
        uids: &[u32],
        query: &str,
        full_body: bool,
    ) -> ProtocolResult<Vec<FetchedRaw>> {
        if uids.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity(uids.len());
        for chunk in uids.chunks(50) {
            let set = uid_set(chunk);
            let fetches: Vec<Fetch> = {
                let stream = with_timeout("UID FETCH", self.session.uid_fetch(&set, query))
                    .await?
                    .map_err(|e| map_imap("UID FETCH", e))?;
                with_timeout("UID FETCH collect", stream.try_collect())
                    .await?
                    .map_err(|e| map_imap("UID FETCH", e))?
            };
            for fetch in &fetches {
                let Some(uid) = fetch.uid else { continue };
                let raw = if full_body {
                    fetch.body()
                } else {
                    fetch.header()
                };
                let Some(raw) = raw else { continue };
                out.push(FetchedRaw {
                    uid,
                    flags: fetch_flags(fetch),
                    modseq: fetch.modseq,
                    size: fetch.size,
                    internal_date: fetch.internal_date().map(|d| d.with_timezone(&Utc)),
                    raw: raw.to_vec(),
                });
            }
        }
        out.sort_by_key(|f| f.uid);
        Ok(out)
    }

    /// Adds (`\\Seen`, `\\Flagged`, `\\Answered`) or removes a system flag on one UID.
    pub async fn store_flag(&mut self, uid: u32, flag: &str, value: bool) -> ProtocolResult<()> {
        let system_flag = normalize_system_flag(flag)?;
        let op = if value {
            "+FLAGS.SILENT"
        } else {
            "-FLAGS.SILENT"
        };
        let query = format!("{op} ({system_flag})");
        {
            let stream = with_timeout("UID STORE", self.session.uid_store(uid.to_string(), &query))
                .await?
                .map_err(|e| map_imap("UID STORE", e))?;
            let _: Vec<Fetch> = with_timeout("UID STORE collect", stream.try_collect())
                .await?
                .map_err(|e| map_imap("UID STORE", e))?;
        }
        Ok(())
    }

    /// Moves a message to another mailbox: `UID MOVE` when supported, otherwise
    /// `UID COPY` + `\\Deleted` + `UID EXPUNGE`/`EXPUNGE`.
    pub async fn move_uid(&mut self, uid: u32, destination: &str) -> ProtocolResult<()> {
        let capabilities = with_timeout("CAPABILITY", self.session.capabilities())
            .await?
            .map_err(|e| map_imap("CAPABILITY", e))?;
        if capabilities.has_str("MOVE") {
            with_timeout(
                "UID MOVE",
                self.session.uid_mv(uid.to_string(), destination),
            )
            .await?
            .map_err(|e| map_imap("UID MOVE", e))?;
            return Ok(());
        }
        with_timeout(
            "UID COPY",
            self.session.uid_copy(uid.to_string(), destination),
        )
        .await?
        .map_err(|e| map_imap("UID COPY", e))?;
        self.delete_uid(uid).await
    }

    /// Permanently removes one UID from the selected mailbox (`\\Deleted` + expunge).
    pub async fn delete_uid(&mut self, uid: u32) -> ProtocolResult<()> {
        self.store_flag(uid, "deleted", true).await?;
        let capabilities = with_timeout("CAPABILITY", self.session.capabilities())
            .await?
            .map_err(|e| map_imap("CAPABILITY", e))?;
        if capabilities.has_str("UIDPLUS") {
            {
                let stream = with_timeout("UID EXPUNGE", self.session.uid_expunge(uid.to_string()))
                    .await?
                    .map_err(|e| map_imap("UID EXPUNGE", e))?;
                let _: Vec<Uid> = with_timeout("UID EXPUNGE collect", stream.try_collect())
                    .await?
                    .map_err(|e| map_imap("UID EXPUNGE", e))?;
            }
        } else {
            let stream = with_timeout("EXPUNGE", self.session.expunge())
                .await?
                .map_err(|e| map_imap("EXPUNGE", e))?;
            let _: Vec<u32> = with_timeout("EXPUNGE collect", stream.try_collect())
                .await?
                .map_err(|e| map_imap("EXPUNGE", e))?;
        }
        Ok(())
    }

    /// Appends a message to a mailbox (used to keep a copy of sent mail in Sent).
    pub async fn append_message(
        &mut self,
        mailbox: &str,
        raw: &[u8],
        seen: bool,
    ) -> ProtocolResult<()> {
        let flags = if seen { Some("\\Seen") } else { None };
        with_timeout("APPEND", self.session.append(mailbox, flags, None, raw))
            .await?
            .map_err(|e| map_imap("APPEND", e))
    }

    /// Sends LOGOUT. Errors are ignored because the session is being discarded anyway.
    pub async fn logout(mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(5), self.session.logout()).await;
    }
}

async fn read_greeting_plain(client: &mut Client<TcpStream>) -> ProtocolResult<()> {
    // Same logic as `read_greeting`, generic over the plain TCP client used before STARTTLS.
    match with_timeout("greeting", client.read_response()).await? {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(ProtocolError::Imap(
            "server closed the connection before greeting".into(),
        )),
        Err(e) => Err(ProtocolError::Io(e)),
    }
}

fn uid_set(uids: &[u32]) -> String {
    uids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn normalize_system_flag(flag: &str) -> ProtocolResult<&'static str> {
    match flag.trim_start_matches('\\').to_ascii_lowercase().as_str() {
        "seen" => Ok("\\Seen"),
        "flagged" => Ok("\\Flagged"),
        "answered" => Ok("\\Answered"),
        "deleted" => Ok("\\Deleted"),
        "draft" => Ok("\\Draft"),
        _ => Err(ProtocolError::Config(format!(
            "unsupported IMAP system flag: {flag}"
        ))),
    }
}

/// Converts async-imap flags (`Flag::Seen`, `Flag::Custom("$forwarded")`) into raw lowercase names.
fn fetch_flags(fetch: &Fetch) -> MessageFlags {
    let raw: Vec<String> = fetch
        .flags()
        .map(|flag| {
            let dbg = format!("{flag:?}");
            if let Some(rest) = dbg.strip_prefix("Custom(\"") {
                rest.trim_end_matches("\")").to_string()
            } else {
                dbg.to_ascii_lowercase()
            }
        })
        .collect();
    RawFlags(raw).to_parsed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uid_sets_are_comma_separated() {
        assert_eq!(uid_set(&[1]), "1");
        assert_eq!(uid_set(&[2, 5, 9]), "2,5,9");
        assert_eq!(uid_set(&[]), "");
    }

    #[test]
    fn system_flags_are_normalized_and_unknown_rejected() {
        assert_eq!(normalize_system_flag("seen").expect("seen"), "\\Seen");
        assert_eq!(
            normalize_system_flag("\\Flagged").expect("flagged"),
            "\\Flagged"
        );
        assert_eq!(
            normalize_system_flag("ANSWERED").expect("answered"),
            "\\Answered"
        );
        assert!(normalize_system_flag("custom").is_err());
        // Guards against header/command injection through flag names.
        assert!(normalize_system_flag("seen)\r\nA001 DELETE INBOX").is_err());
    }

    #[test]
    fn server_validation_rejects_empty_host_and_zero_port() {
        let empty = ServerConfig::new("  ", 993, ConnectionSecurity::Tls);
        assert!(matches!(
            validate_server(&empty),
            Err(ProtocolError::Config(_))
        ));
        let zero = ServerConfig::new("imap.example.org", 0, ConnectionSecurity::Tls);
        assert!(matches!(
            validate_server(&zero),
            Err(ProtocolError::Config(_))
        ));
        let injected = ServerConfig::new(
            "imap.example.org\r\n.evil.test",
            993,
            ConnectionSecurity::Tls,
        );
        assert!(matches!(
            validate_server(&injected),
            Err(ProtocolError::Config(_))
        ));
        let ok = ServerConfig::new("imap.example.org", 993, ConnectionSecurity::Tls);
        assert!(validate_server(&ok).is_ok());
    }

    #[test]
    fn xoauth2_authenticator_produces_initial_response_then_empty() {
        let mut auth = XOAuth2 {
            user: "user@example.org".into(),
            token: "token-123".into(),
            first: true,
        };
        let first = auth.process(b"");
        assert_eq!(
            first,
            b"user=user@example.org\x01auth=Bearer token-123\x01\x01".to_vec()
        );
        let second = auth.process(b"eyJzdGF0dXMiOiI0MDAiLCJzY2hlbWVzIjoiQmVhcmVyIn0=");
        assert!(second.is_empty());
    }

    #[tokio::test]
    async fn connect_rejects_invalid_configuration_before_network() {
        let server = ServerConfig::new("", 993, ConnectionSecurity::Tls);
        let credentials = ImapCredentials {
            username: "u@example.org".into(),
            secret: Secret::new("pw"),
            oauth: false,
        };
        let result = ImapClient::connect(&server, &credentials).await;
        assert!(
            matches!(result, Err(ProtocolError::Config(_))),
            "unexpected: {result:?}"
        );
    }
}
