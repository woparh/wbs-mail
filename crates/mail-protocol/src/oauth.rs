//! OAuth 2.0 authorization-code flow with PKCE (RFC 7636) and a loopback redirect.
//!
//! The flow matches what desktop mail clients use for Google, Yandex, VK Mail and Microsoft:
//! 1. bind a loopback listener on `127.0.0.1:53682` (or an ephemeral port);
//! 2. open the authorization URL in the system browser;
//! 3. receive `GET /callback?code=...&state=...` on the loopback listener;
//! 4. exchange the code with the PKCE verifier at the provider token endpoint.
//!
//! Client IDs/secrets are read from environment variables (`WBSMAIL_<PROVIDER>_CLIENT_ID`,
//! `WBSMAIL_<PROVIDER>_CLIENT_SECRET`). They are never stored in the database or logs.

use std::fmt;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use oauth2::basic::{BasicClient, BasicTokenType};
use oauth2::{
    AuthType, AuthUrl, AuthorizationCode, ClientId, ClientSecret, CsrfToken, EmptyExtraTokenFields,
    EndpointNotSet, EndpointSet, PkceCodeChallenge, PkceCodeVerifier, RedirectUrl, RefreshToken,
    Scope, StandardTokenResponse, TokenResponse, TokenUrl,
};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use wbs_mail_domain::OAuthProviderKind;

/// Basic client with authorization and token endpoints configured.
type OAuthClient =
    BasicClient<EndpointSet, EndpointNotSet, EndpointNotSet, EndpointNotSet, EndpointSet>;

use crate::error::{ProtocolError, ProtocolResult};
use crate::secret::Secret;

/// Default loopback redirect port. Must match the redirect URI registered with providers
/// that require pre-registered redirect URIs (Google "Desktop app" clients accept any loopback port).
pub const DEFAULT_LOOPBACK_PORT: u16 = 53682;

/// Static endpoints and scopes for a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthEndpoints {
    pub auth_uri: &'static str,
    pub token_uri: &'static str,
    pub scopes: &'static [&'static str],
    pub extra_auth_params: &'static [(&'static str, &'static str)],
}

/// Endpoints and scopes verified against provider documentation at design time.
pub fn endpoints(provider: OAuthProviderKind) -> OAuthEndpoints {
    match provider {
        OAuthProviderKind::Google => OAuthEndpoints {
            auth_uri: "https://accounts.google.com/o/oauth2/v2/auth",
            token_uri: "https://oauth2.googleapis.com/token",
            // Restricted scope: requires Google app verification / CASA before public use.
            scopes: &["https://mail.google.com/"],
            extra_auth_params: &[("access_type", "offline"), ("prompt", "consent")],
        },
        OAuthProviderKind::Yandex => OAuthEndpoints {
            auth_uri: "https://oauth.yandex.ru/authorize",
            token_uri: "https://oauth.yandex.ru/token",
            scopes: &["mail:imap_full", "mail:smtp"],
            extra_auth_params: &[],
        },
        OAuthProviderKind::VkMail => OAuthEndpoints {
            auth_uri: "https://oauth.mail.ru/login",
            token_uri: "https://oauth.mail.ru/token",
            scopes: &["openid", "email", "mail.imap", "offline_access"],
            extra_auth_params: &[],
        },
        OAuthProviderKind::Microsoft => OAuthEndpoints {
            auth_uri: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            token_uri: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            scopes: &[
                "offline_access",
                "https://outlook.office.com/IMAP.AccessAsUser.All",
                "https://outlook.office.com/SMTP.Send",
            ],
            extra_auth_params: &[],
        },
    }
}

/// Everything needed to run an OAuth flow for one provider.
#[derive(Debug, Clone)]
pub struct OAuthConfig {
    pub provider: OAuthProviderKind,
    pub client_id: String,
    pub client_secret: Option<Secret>,
    pub auth_uri: String,
    pub token_uri: String,
    pub scopes: Vec<String>,
    pub extra_auth_params: Vec<(String, String)>,
}

impl OAuthConfig {
    /// Builds a config from provider defaults plus `WBSMAIL_*` environment variables.
    pub fn for_provider(provider: OAuthProviderKind) -> ProtocolResult<Self> {
        Self::from_lookup(provider, &|name| std::env::var(name).ok())
    }

    fn from_lookup(
        provider: OAuthProviderKind,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> ProtocolResult<Self> {
        let client_id = lookup(provider.env_client_id())
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                ProtocolError::Config(format!(
                    "OAuth client ID is not configured: set {} for {}",
                    provider.env_client_id(),
                    provider.label()
                ))
            })?;
        let client_secret = lookup(provider.env_client_secret())
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(Secret::new);
        Ok(Self::with_defaults(provider, client_id, client_secret))
    }

    /// Builds a config from defaults and explicit client credentials (no environment access).
    pub fn with_defaults(
        provider: OAuthProviderKind,
        client_id: impl Into<String>,
        client_secret: Option<Secret>,
    ) -> Self {
        let ep = endpoints(provider);
        Self {
            provider,
            client_id: client_id.into(),
            client_secret,
            auth_uri: ep.auth_uri.to_string(),
            token_uri: ep.token_uri.to_string(),
            scopes: ep.scopes.iter().map(|s| (*s).to_string()).collect(),
            extra_auth_params: ep
                .extra_auth_params
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
        }
    }
}

/// OAuth tokens as persisted per account (JSON inside a [`Secret`]).
#[derive(Clone)]
pub struct OAuthTokens {
    pub access_token: Secret,
    pub refresh_token: Option<Secret>,
    pub expires_at: Option<DateTime<Utc>>,
    pub scopes: Vec<String>,
    pub token_type: String,
}

impl fmt::Debug for OAuthTokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthTokens")
            .field("access_token", &self.access_token)
            .field("refresh_token", &self.refresh_token)
            .field("expires_at", &self.expires_at)
            .field("scopes", &self.scopes)
            .field("token_type", &self.token_type)
            .finish()
    }
}

#[derive(Serialize, Deserialize)]
struct StoredTokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<DateTime<Utc>>,
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default = "default_token_type")]
    token_type: String,
}

fn default_token_type() -> String {
    "Bearer".to_string()
}

impl OAuthTokens {
    /// Serializes tokens into a single [`Secret`] suitable for a secret store.
    pub fn encode(&self) -> Secret {
        let stored = StoredTokens {
            access_token: self.access_token.expose().to_string(),
            refresh_token: self.refresh_token.as_ref().map(|t| t.expose().to_string()),
            expires_at: self.expires_at,
            scopes: self.scopes.clone(),
            token_type: self.token_type.clone(),
        };
        let json = serde_json::to_string(&stored).unwrap_or_default();
        Secret::new(json)
    }

    /// Parses tokens previously produced by [`OAuthTokens::encode`].
    pub fn decode(secret: &Secret) -> ProtocolResult<Self> {
        let stored: StoredTokens = serde_json::from_str(secret.expose()).map_err(|e| {
            ProtocolError::OAuth(format!("stored token bundle is not valid JSON: {e}"))
        })?;
        if stored.access_token.is_empty() {
            return Err(ProtocolError::OAuth(
                "stored token bundle has no access token".into(),
            ));
        }
        Ok(Self {
            access_token: Secret::new(stored.access_token),
            refresh_token: stored
                .refresh_token
                .filter(|t| !t.is_empty())
                .map(Secret::new),
            expires_at: stored.expires_at,
            scopes: stored.scopes,
            token_type: stored.token_type,
        })
    }

    /// True when the access token is expired or expires within `leeway`.
    pub fn is_expired(&self, now: DateTime<Utc>, leeway: chrono::Duration) -> bool {
        match self.expires_at {
            Some(at) => at - leeway <= now,
            None => false,
        }
    }
}

fn build_client(config: &OAuthConfig, redirect_uri: Option<&str>) -> ProtocolResult<OAuthClient> {
    let mut client = BasicClient::new(ClientId::new(config.client_id.clone()))
        .set_auth_uri(
            AuthUrl::new(config.auth_uri.clone())
                .map_err(|e| ProtocolError::Config(format!("invalid OAuth auth URI: {e}")))?,
        )
        .set_token_uri(
            TokenUrl::new(config.token_uri.clone())
                .map_err(|e| ProtocolError::Config(format!("invalid OAuth token URI: {e}")))?,
        )
        // Public clients (desktop/mobile) authenticate with client_id/secret in the request body.
        .set_auth_type(AuthType::RequestBody);
    if let Some(secret) = &config.client_secret {
        client = client.set_client_secret(ClientSecret::new(secret.expose().to_string()));
    }
    if let Some(uri) = redirect_uri {
        client = client.set_redirect_uri(
            RedirectUrl::new(uri.to_string())
                .map_err(|e| ProtocolError::Config(format!("invalid redirect URI: {e}")))?,
        );
    }
    Ok(client)
}

fn http_client() -> ProtocolResult<reqwest::Client> {
    // Redirects are disabled: the token endpoint must answer directly.
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| ProtocolError::OAuth(format!("HTTP client: {e}")))
}

fn token_response_to_tokens(
    response: StandardTokenResponse<EmptyExtraTokenFields, BasicTokenType>,
    previous_refresh: Option<&Secret>,
    now: DateTime<Utc>,
) -> OAuthTokens {
    let expires_at = response
        .expires_in()
        .map(|d| now + chrono::Duration::seconds(d.as_secs() as i64));
    let refresh_token = response
        .refresh_token()
        .map(|t| Secret::new(t.secret().to_string()))
        .or_else(|| previous_refresh.cloned());
    let scopes = response
        .scopes()
        .map(|list| list.iter().map(|s| s.to_string()).collect())
        .unwrap_or_default();
    OAuthTokens {
        access_token: Secret::new(response.access_token().secret().to_string()),
        refresh_token,
        expires_at,
        scopes,
        token_type: "Bearer".to_string(),
    }
}

/// A pending authorization-code flow with a live loopback listener.
pub struct OAuthSession {
    provider: OAuthProviderKind,
    client: OAuthClient,
    http: reqwest::Client,
    listener: TcpListener,
    state: String,
    pkce_verifier: PkceCodeVerifier,
    authorize_url: String,
    redirect_uri: String,
}

impl fmt::Debug for OAuthSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The authorize URL carries the CSRF state and PKCE challenge, so it is not printed.
        f.debug_struct("OAuthSession")
            .field("provider", &self.provider)
            .field("redirect_uri", &self.redirect_uri)
            .finish_non_exhaustive()
    }
}

impl OAuthSession {
    /// Binds the loopback listener and prepares the PKCE authorization URL.
    ///
    /// `port = 0` lets the OS pick a free port (useful in tests); the redirect URI is built
    /// from the actually bound port.
    pub async fn start(config: OAuthConfig, port: u16) -> ProtocolResult<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .await
            .map_err(|e| ProtocolError::OAuth(format!("cannot bind loopback port {port}: {e}")))?;
        let bound_port = listener
            .local_addr()
            .map_err(|e| ProtocolError::OAuth(format!("loopback local_addr: {e}")))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{bound_port}/callback");
        let client = build_client(&config, Some(&redirect_uri))?;

        let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();
        let mut request = client
            .authorize_url(CsrfToken::new_random)
            .set_pkce_challenge(pkce_challenge);
        for scope in &config.scopes {
            request = request.add_scope(Scope::new(scope.clone()));
        }
        for (name, value) in &config.extra_auth_params {
            request = request.add_extra_param(name.clone(), value.clone());
        }
        let (authorize_url, csrf) = request.url();
        let state = csrf.secret().to_string();

        Ok(Self {
            provider: config.provider,
            client,
            http: http_client()?,
            listener,
            state,
            pkce_verifier,
            authorize_url: authorize_url.to_string(),
            redirect_uri,
        })
    }

    pub fn provider(&self) -> OAuthProviderKind {
        self.provider
    }

    pub fn authorize_url(&self) -> &str {
        &self.authorize_url
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// Local address (host, port) the loopback listener is bound to.
    pub fn local_addr(&self) -> ProtocolResult<std::net::SocketAddr> {
        self.listener
            .local_addr()
            .map_err(|e| ProtocolError::OAuth(format!("loopback local_addr: {e}")))
    }

    /// Waits for the browser redirect on `/callback`.
    ///
    /// Requests for other paths (for example `/favicon.ico`) are answered with 404 and ignored.
    /// Returns the authorization code after validating `state`.
    pub async fn wait_for_callback(&self, timeout: Duration) -> ProtocolResult<String> {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(ProtocolError::Timeout(
                    "OAuth callback was not received in time".into(),
                ));
            }
            let (mut stream, _) = match tokio::time::timeout(remaining, self.listener.accept())
                .await
            {
                Ok(Ok(pair)) => pair,
                Ok(Err(e)) => return Err(ProtocolError::OAuth(format!("loopback accept: {e}"))),
                Err(_) => {
                    return Err(ProtocolError::Timeout(
                        "OAuth callback was not received in time".into(),
                    ));
                }
            };

            let request = read_http_request(&mut stream).await;
            let Some(target) = request else {
                let _ = write_http_response(&mut stream, 400, "Bad Request", "<p>Bad request</p>")
                    .await;
                continue;
            };
            let (path, query) = match target.split_once('?') {
                Some((p, q)) => (p, q),
                None => (target.as_str(), ""),
            };
            if path != "/callback" {
                let _ =
                    write_http_response(&mut stream, 404, "Not Found", "<p>Not found</p>").await;
                continue;
            }

            let params: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes())
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            let param = |name: &str| -> Option<String> {
                params
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
            };

            if let Some(error) = param("error") {
                let description = param("error_description").unwrap_or_default();
                let body = "<!doctype html><meta charset=\"utf-8\"><title>WBS Mail</title><body style=\"font-family:system-ui;background:#0a0e1e;color:#eef2ff;display:grid;place-items:center;height:100vh;margin:0\"><div style=\"text-align:center\"><h2>Не удалось войти</h2><p>Можно закрыть эту вкладку и вернуться в WBS Mail.</p></div></body>";
                let _ = write_http_response(&mut stream, 400, "Bad Request", body).await;
                return Err(ProtocolError::Auth(format!(
                    "authorization was denied: {error} {description}"
                )));
            }

            let state_ok = param("state").as_deref() == Some(self.state.as_str());
            let code = param("code").filter(|c| !c.is_empty());
            match (state_ok, code) {
                (true, Some(code)) => {
                    let body = "<!doctype html><meta charset=\"utf-8\"><title>WBS Mail</title><body style=\"font-family:system-ui;background:#0a0e1e;color:#eef2ff;display:grid;place-items:center;height:100vh;margin:0\"><div style=\"text-align:center\"><h2>Готово</h2><p>Вход подтверждён. Можно закрыть эту вкладку и вернуться в WBS Mail.</p></div></body>";
                    let _ = write_http_response(&mut stream, 200, "OK", body).await;
                    return Ok(code);
                }
                (false, _) => {
                    let _ = write_http_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        "<p>Invalid state</p>",
                    )
                    .await;
                    return Err(ProtocolError::Auth(
                        "OAuth state mismatch: the callback did not belong to this sign-in attempt"
                            .into(),
                    ));
                }
                (true, None) => {
                    let _ =
                        write_http_response(&mut stream, 400, "Bad Request", "<p>Missing code</p>")
                            .await;
                    return Err(ProtocolError::Auth(
                        "OAuth callback has no authorization code".into(),
                    ));
                }
            }
        }
    }

    /// Exchanges the authorization code for tokens (consumes the session and its PKCE verifier).
    pub async fn exchange_code(self, code: &str) -> ProtocolResult<OAuthTokens> {
        let now = Utc::now();
        let response = self
            .client
            .exchange_code(AuthorizationCode::new(code.to_string()))
            .set_pkce_verifier(self.pkce_verifier)
            .request_async(&self.http)
            .await
            .map_err(|e| ProtocolError::OAuth(format!("token exchange failed: {e}")))?;
        Ok(token_response_to_tokens(response, None, now))
    }
}

/// Refreshes an access token using a stored refresh token.
pub async fn refresh_oauth_tokens(
    config: &OAuthConfig,
    refresh_token: &Secret,
    scopes: &[String],
) -> ProtocolResult<OAuthTokens> {
    let client = build_client(config, None)?;
    let http = http_client()?;
    let now = Utc::now();
    let refresh = RefreshToken::new(refresh_token.expose().to_string());
    let mut request = client.exchange_refresh_token(&refresh);
    if !scopes.is_empty() {
        let scope_values: Vec<Scope> = scopes.iter().cloned().map(Scope::new).collect();
        request = request.add_scopes(scope_values);
    }
    let response = request
        .request_async(&http)
        .await
        .map_err(|e| ProtocolError::OAuth(format!("token refresh failed: {e}")))?;
    let mut tokens = token_response_to_tokens(response, Some(refresh_token), now);
    if tokens.scopes.is_empty() {
        // RFC 6749 §5.1: a missing `scope` in a refresh response means the original scope set.
        tokens.scopes = scopes.to_vec();
    }
    Ok(tokens)
}

async fn read_http_request(stream: &mut tokio::net::TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || buf.len() > 16 * 1024 {
            break;
        }
        let n = match tokio::time::timeout(remaining, stream.read(&mut chunk)).await {
            Ok(Ok(n)) => n,
            _ => break,
        };
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let line = text.lines().next()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?;
    let target = parts.next()?;
    if method != "GET" || !target.starts_with('/') {
        return None;
    }
    Some(target.to_string())
}

async fn write_http_response(
    stream: &mut tokio::net::TcpStream,
    status: u16,
    reason: &str,
    body: &str,
) -> std::io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio::sync::oneshot;
    use url::Url;

    /// Starts a one-shot mock token endpoint; returns its base URL and a receiver with the
    /// raw request body.
    async fn spawn_token_server(
        response_json: &'static str,
    ) -> (String, oneshot::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
        let addr = listener.local_addr().expect("addr");
        let (tx, rx) = oneshot::channel();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let mut expected_len: Option<usize> = None;
            loop {
                let n = socket.read(&mut chunk).await.expect("read");
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if expected_len.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let head = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    expected_len = Some(pos + 4 + len);
                }
                if let Some(total) = expected_len
                    && buf.len() >= total
                {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&buf).to_string();
            let body = text
                .split_once("\r\n\r\n")
                .map(|(_, b)| b.to_string())
                .unwrap_or_default();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_json.len(),
                response_json
            );
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = tx.send(body);
        });
        (format!("http://{addr}/token"), rx)
    }

    fn test_config(token_uri: String) -> OAuthConfig {
        OAuthConfig {
            provider: OAuthProviderKind::Google,
            client_id: "test-client-id".into(),
            client_secret: Some(Secret::new("test-client-secret")),
            auth_uri: "https://accounts.example.test/authorize".into(),
            token_uri,
            scopes: vec!["scope.one".into(), "scope.two".into()],
            extra_auth_params: vec![("access_type".into(), "offline".into())],
        }
    }

    async fn http_get(addr: std::net::SocketAddr, target: &str) -> String {
        let mut stream = TcpStream::connect(addr).await.expect("connect loopback");
        let request =
            format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await.expect("write");
        let mut response = Vec::new();
        stream
            .read_to_end(&mut response)
            .await
            .expect("read response");
        String::from_utf8_lossy(&response).to_string()
    }

    #[test]
    fn provider_endpoints_cover_required_scopes() {
        let google = endpoints(OAuthProviderKind::Google);
        assert_eq!(google.scopes, &["https://mail.google.com/"]);
        assert!(google.auth_uri.starts_with("https://"));
        let yandex = endpoints(OAuthProviderKind::Yandex);
        assert!(yandex.scopes.contains(&"mail:imap_full"));
        assert!(yandex.scopes.contains(&"mail:smtp"));
        let vk = endpoints(OAuthProviderKind::VkMail);
        assert!(vk.scopes.contains(&"mail.imap"));
        let ms = endpoints(OAuthProviderKind::Microsoft);
        assert!(
            ms.scopes
                .iter()
                .any(|s| s.contains("IMAP.AccessAsUser.All"))
        );
        assert!(ms.scopes.iter().any(|s| s.contains("SMTP.Send")));
        assert!(ms.scopes.contains(&"offline_access"));
    }

    #[test]
    fn missing_or_present_env_credentials() {
        let missing = OAuthConfig::from_lookup(OAuthProviderKind::VkMail, &|_| None);
        match missing {
            Err(ProtocolError::Config(message)) => {
                assert!(message.contains("WBSMAIL_VK_CLIENT_ID"))
            }
            other => panic!("expected config error, got {other:?}"),
        }
        let present = OAuthConfig::from_lookup(OAuthProviderKind::Yandex, &|name| match name {
            "WBSMAIL_YANDEX_CLIENT_ID" => Some(" cid ".into()),
            "WBSMAIL_YANDEX_CLIENT_SECRET" => Some("csecret".into()),
            _ => None,
        })
        .expect("config");
        assert_eq!(present.client_id, "cid");
        assert_eq!(present.client_secret.expect("secret").expose(), "csecret");
        assert_eq!(
            present.scopes,
            vec!["mail:imap_full".to_string(), "mail:smtp".to_string()]
        );
        assert!(present.token_uri.starts_with("https://oauth.yandex"));
    }

    #[test]
    fn token_bundle_round_trip_is_redacted() {
        let tokens = OAuthTokens {
            access_token: Secret::new("access-123"),
            refresh_token: Some(Secret::new("refresh-456")),
            expires_at: DateTime::from_timestamp(1_800_000_000, 0),
            scopes: vec!["scope.one".into()],
            token_type: "Bearer".into(),
        };
        let encoded = tokens.encode();
        assert!(!encoded.expose().is_empty());
        assert!(!format!("{tokens:?}").contains("access-123"));
        assert!(!format!("{tokens:?}").contains("refresh-456"));
        let decoded = OAuthTokens::decode(&encoded).expect("decode");
        assert_eq!(decoded.access_token.expose(), "access-123");
        assert_eq!(
            decoded.refresh_token.as_ref().expect("refresh").expose(),
            "refresh-456"
        );
        assert_eq!(decoded.expires_at, tokens.expires_at);
        assert_eq!(decoded.scopes, tokens.scopes);
        assert!(!decoded.is_expired(
            DateTime::from_timestamp(1_799_000_000, 0).expect("ts"),
            chrono::Duration::seconds(60)
        ));
        assert!(decoded.is_expired(
            DateTime::from_timestamp(1_800_000_000, 0).expect("ts"),
            chrono::Duration::seconds(0)
        ));
        assert!(OAuthTokens::decode(&Secret::new("not json")).is_err());
    }

    #[test]
    fn secrets_never_appear_in_authorize_url_or_debug() {
        let config = test_config("https://tokens.example.test/token".into());
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let session = runtime
            .block_on(OAuthSession::start(config, 0))
            .expect("start");
        let url = Url::parse(session.authorize_url()).expect("url");
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let get = |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(get("client_id").as_deref(), Some("test-client-id"));
        assert_eq!(get("response_type").as_deref(), Some("code"));
        assert_eq!(get("code_challenge_method").as_deref(), Some("S256"));
        assert!(get("code_challenge").is_some());
        assert!(get("state").is_some());
        assert_eq!(get("scope").as_deref(), Some("scope.one scope.two"));
        assert_eq!(get("access_type").as_deref(), Some("offline"));
        assert!(
            get("redirect_uri")
                .expect("redirect")
                .starts_with("http://127.0.0.1:")
        );
        assert!(
            get("redirect_uri")
                .expect("redirect")
                .ends_with("/callback")
        );
        assert!(!session.authorize_url().contains("test-client-secret"));
        assert!(!format!("{session:?}").contains(&get("state").expect("state")));
    }

    #[test]
    fn full_loopback_pkce_flow_exchanges_code() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        runtime.block_on(async {
            let (token_uri, rx) = spawn_token_server(
                r#"{"access_token":"at-1","token_type":"Bearer","expires_in":3600,"refresh_token":"rt-1","scope":"scope.one"}"#,
            )
            .await;
            let session = OAuthSession::start(test_config(token_uri), 0).await.expect("start session");
            let addr = session.local_addr().expect("addr");
            let auth_url = Url::parse(session.authorize_url()).expect("url");
            let state = auth_url
                .query_pairs()
                .find(|(k, _)| k == "state")
                .map(|(_, v)| v.into_owned())
                .expect("state");
            let challenge = auth_url
                .query_pairs()
                .find(|(k, _)| k == "code_challenge")
                .map(|(_, v)| v.into_owned())
                .expect("challenge");

            let client = tokio::spawn(async move {
                // Browsers also ask for favicon; it must not abort the flow.
                let favicon = http_get(addr, "/favicon.ico").await;
                assert!(favicon.starts_with("HTTP/1.1 404"), "favicon response: {favicon}");
                let callback = http_get(addr, &format!("/callback?code=auth-code-42&state={state}")).await;
                assert!(callback.starts_with("HTTP/1.1 200"), "callback response: {callback}");
                assert!(callback.contains("Можно закрыть"));
            });

            let code = session.wait_for_callback(Duration::from_secs(5)).await.expect("callback");
            assert_eq!(code, "auth-code-42");
            client.await.expect("client task");

            let tokens = session.exchange_code(&code).await.expect("exchange");
            assert_eq!(tokens.access_token.expose(), "at-1");
            assert_eq!(tokens.refresh_token.expect("refresh").expose(), "rt-1");
            assert_eq!(tokens.scopes, vec!["scope.one".to_string()]);
            let expires_at = tokens.expires_at.expect("expiry");
            let delta = (expires_at - Utc::now()).num_seconds();
            assert!((3500..=3600).contains(&delta), "delta = {delta}");

            let body = rx.await.expect("request body");
            let form: Vec<(String, String)> = url::form_urlencoded::parse(body.as_bytes())
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            let field = |name: &str| form.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
            assert_eq!(field("grant_type").as_deref(), Some("authorization_code"));
            assert_eq!(field("code").as_deref(), Some("auth-code-42"));
            assert_eq!(field("client_id").as_deref(), Some("test-client-id"));
            assert_eq!(field("client_secret").as_deref(), Some("test-client-secret"));
            assert_eq!(field("redirect_uri").as_deref(), Some("http://127.0.0.1:".to_string() + &addr.port().to_string() + "/callback").as_deref());
            let verifier = field("code_verifier").expect("pkce verifier");
            assert!(verifier.len() >= 43);
            // Verify S256(verifier) matches the challenge from the authorization URL.
            use base64::Engine;
            use sha2::{Digest, Sha256};
            let digest = Sha256::digest(verifier.as_bytes());
            let computed = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);
            assert_eq!(computed, challenge);
        });
    }

    #[test]
    fn callback_with_wrong_state_is_rejected() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        runtime.block_on(async {
            let session =
                OAuthSession::start(test_config("https://tokens.example.test/token".into()), 0)
                    .await
                    .expect("start");
            let addr = session.local_addr().expect("addr");
            let client =
                tokio::spawn(
                    async move { http_get(addr, "/callback?code=evil&state=wrong").await },
                );
            let result = session.wait_for_callback(Duration::from_secs(5)).await;
            let response = client.await.expect("client");
            assert!(
                matches!(result, Err(ProtocolError::Auth(_))),
                "result = {result:?}"
            );
            assert!(response.starts_with("HTTP/1.1 400"));
        });
    }

    #[test]
    fn callback_with_provider_error_is_rejected() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        runtime.block_on(async {
            let session = OAuthSession::start(test_config("https://tokens.example.test/token".into()), 0)
                .await
                .expect("start");
            let addr = session.local_addr().expect("addr");
            let auth_url = Url::parse(session.authorize_url()).expect("url");
            let state = auth_url
                .query_pairs()
                .find(|(k, _)| k == "state")
                .map(|(_, v)| v.into_owned())
                .expect("state");
            let client = tokio::spawn(async move {
                http_get(addr, &format!("/callback?error=access_denied&error_description=user+cancelled&state={state}")).await
            });
            let result = session.wait_for_callback(Duration::from_secs(5)).await;
            let response = client.await.expect("client");
            match result {
                Err(ProtocolError::Auth(message)) => assert!(message.contains("access_denied")),
                other => panic!("expected auth error, got {other:?}"),
            }
            assert!(response.starts_with("HTTP/1.1 400"));
        });
    }

    #[test]
    fn callback_timeout_is_reported() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        runtime.block_on(async {
            let session =
                OAuthSession::start(test_config("https://tokens.example.test/token".into()), 0)
                    .await
                    .expect("start");
            let result = session.wait_for_callback(Duration::from_millis(120)).await;
            assert!(
                matches!(result, Err(ProtocolError::Timeout(_))),
                "result = {result:?}"
            );
        });
    }

    #[test]
    fn refresh_keeps_old_refresh_token_when_not_rotated() {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        runtime.block_on(async {
            let (token_uri, rx) = spawn_token_server(
                r#"{"access_token":"at-2","token_type":"Bearer","expires_in":1800}"#,
            )
            .await;
            let config = test_config(token_uri);
            let tokens =
                refresh_oauth_tokens(&config, &Secret::new("rt-old"), &["scope.one".to_string()])
                    .await
                    .expect("refresh");
            assert_eq!(tokens.access_token.expose(), "at-2");
            assert_eq!(
                tokens.refresh_token.expect("kept refresh").expose(),
                "rt-old"
            );
            assert_eq!(tokens.scopes, vec!["scope.one".to_string()]);
            let body = rx.await.expect("body");
            let form: Vec<(String, String)> = url::form_urlencoded::parse(body.as_bytes())
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            let field = |name: &str| form.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
            assert_eq!(field("grant_type").as_deref(), Some("refresh_token"));
            assert_eq!(field("refresh_token").as_deref(), Some("rt-old"));
        });
    }
}
