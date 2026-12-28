//! Real IMAP/SMTP backend built on `wbs-mail-protocol`.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use chrono::{Duration, Utc};
use wbs_mail_domain::{Account, AuthKind, IncomingMessage};
use wbs_mail_protocol::{
    FetchedRaw, FlagUpdate, ImapClient, ImapCredentials, OAuthTokens, RemoteMailbox, Secret,
    SmtpCredentials, parse_message, send_raw_message,
};
use wbs_mail_store::PendingOp;

use crate::backend::{
    MailBackend, MailboxSyncRequest, MailboxSyncResult, OpApplyResult, SyncRequest, SyncResponse,
};
use crate::error::{SyncError, SyncResult};

/// IMAP (993/143 STARTTLS) + SMTP (465/587 STARTTLS) backend.
#[derive(Debug, Default, Clone, Copy)]
pub struct ImapBackend;

impl ImapBackend {
    pub fn new() -> Self {
        Self
    }
}

fn oauth_access_token(secret: &Secret) -> SyncResult<Secret> {
    let tokens = OAuthTokens::decode(secret)?;
    if tokens.is_expired(Utc::now(), Duration::seconds(60)) {
        return Err(SyncError::Auth(
            "OAuth access token has expired; sign in to the account again".into(),
        ));
    }
    Ok(tokens.access_token.clone())
}

fn imap_credentials(account: &Account, secret: &Secret) -> SyncResult<ImapCredentials> {
    match account.auth_kind {
        AuthKind::AppPassword => Ok(ImapCredentials {
            username: account.username.clone(),
            secret: secret.clone(),
            oauth: false,
        }),
        AuthKind::OAuth2 => Ok(ImapCredentials {
            username: account.username.clone(),
            secret: oauth_access_token(secret)?,
            oauth: true,
        }),
    }
}

fn smtp_credentials(account: &Account, secret: &Secret) -> SyncResult<SmtpCredentials> {
    match account.auth_kind {
        AuthKind::AppPassword => Ok(SmtpCredentials {
            username: account.smtp_login().to_string(),
            secret: secret.clone(),
            oauth: false,
        }),
        AuthKind::OAuth2 => Ok(SmtpCredentials {
            username: account.smtp_login().to_string(),
            secret: oauth_access_token(secret)?,
            oauth: true,
        }),
    }
}

fn row_to_incoming(
    uidvalidity: u32,
    fetched: &FetchedRaw,
    header_only: bool,
) -> Option<IncomingMessage> {
    let parsed = match parse_message(&fetched.raw, header_only) {
        Ok(parsed) => parsed,
        Err(error) => {
            tracing::warn!(uid = fetched.uid, %error, "skipping unparsable message");
            return None;
        }
    };
    Some(IncomingMessage {
        parsed,
        uid: fetched.uid,
        uidvalidity,
        flags: fetched.flags,
        size_bytes: fetched
            .size
            .unwrap_or_else(|| fetched.raw.len().min(u32::MAX as usize) as u32),
        internal_date: fetched.internal_date,
        modseq: fetched.modseq,
        has_body: !header_only,
    })
}

#[async_trait]
impl MailBackend for ImapBackend {
    async fn list_mailboxes(
        &self,
        account: &Account,
        secret: &Secret,
    ) -> SyncResult<Vec<RemoteMailbox>> {
        let credentials = imap_credentials(account, secret)?;
        let mut client = ImapClient::connect(&account.imap, &credentials)
            .await
            .map_err(SyncError::from_protocol)?;
        let list = client
            .list_mailboxes()
            .await
            .map_err(SyncError::from_protocol)?;
        client.logout().await;
        Ok(list)
    }

    async fn sync(
        &self,
        account: &Account,
        secret: &Secret,
        request: &SyncRequest,
    ) -> SyncResult<SyncResponse> {
        let credentials = imap_credentials(account, secret)?;
        let mut client = ImapClient::connect(&account.imap, &credentials)
            .await
            .map_err(SyncError::from_protocol)?;
        let mut response = SyncResponse::default();

        for mailbox in &request.mailboxes {
            match sync_one_mailbox(&mut client, mailbox, request).await {
                Ok(result) => response.mailboxes.push(result),
                Err(error) => {
                    if error.is_connection_failure() {
                        client.logout().await;
                        return Err(error);
                    }
                    response
                        .errors
                        .push((mailbox.name.clone(), error.to_string()));
                }
            }
        }
        client.logout().await;
        Ok(response)
    }

    async fn fetch_body(
        &self,
        account: &Account,
        secret: &Secret,
        mailbox: &str,
        uid: u32,
    ) -> SyncResult<Vec<u8>> {
        let credentials = imap_credentials(account, secret)?;
        let mut client = ImapClient::connect(&account.imap, &credentials)
            .await
            .map_err(SyncError::from_protocol)?;
        let result = async {
            client
                .select(mailbox)
                .await
                .map_err(SyncError::from_protocol)?;
            let mut fetched = client
                .fetch_bodies(&[uid])
                .await
                .map_err(SyncError::from_protocol)?;
            fetched.pop().map(|f| f.raw).ok_or_else(|| {
                SyncError::NotFound(format!("message UID {uid} is no longer in {mailbox}"))
            })
        }
        .await;
        client.logout().await;
        result
    }

    async fn apply_ops(
        &self,
        account: &Account,
        secret: &Secret,
        ops: &[PendingOp],
    ) -> Vec<OpApplyResult> {
        if ops.is_empty() {
            return Vec::new();
        }
        let credentials = match imap_credentials(account, secret) {
            Ok(credentials) => credentials,
            Err(error) => {
                let message = error.to_string();
                let mut results = Vec::with_capacity(ops.len());
                let mut first = Some(error);
                for op in ops {
                    let result = match first.take() {
                        Some(err) => Err(err),
                        None => Err(SyncError::Network(format!("not attempted: {message}"))),
                    };
                    results.push(OpApplyResult {
                        op_id: op.id,
                        result,
                    });
                }
                return results;
            }
        };
        let mut client = match ImapClient::connect(&account.imap, &credentials).await {
            Ok(client) => client,
            Err(error) => {
                let error = SyncError::from_protocol(error);
                let message = error.to_string();
                return ops
                    .iter()
                    .enumerate()
                    .map(|(index, op)| OpApplyResult {
                        op_id: op.id,
                        result: if index == 0 {
                            Err(SyncError::Network(message.clone()))
                        } else {
                            Err(SyncError::Network(format!("not attempted: {message}")))
                        },
                    })
                    .collect();
            }
        };

        let mut results = Vec::with_capacity(ops.len());
        let mut selected: Option<String> = None;
        let mut connection_error: Option<String> = None;

        for op in ops {
            if let Some(message) = &connection_error {
                results.push(OpApplyResult {
                    op_id: op.id,
                    result: Err(SyncError::Network(format!("not attempted: {message}"))),
                });
                continue;
            }
            if selected.as_deref() != Some(op.mailbox_name.as_str()) {
                match client.select(&op.mailbox_name).await {
                    Ok(_) => selected = Some(op.mailbox_name.clone()),
                    Err(error) => {
                        let error = SyncError::from_protocol(error);
                        if error.is_connection_failure() {
                            connection_error = Some(error.to_string());
                        }
                        results.push(OpApplyResult {
                            op_id: op.id,
                            result: Err(error),
                        });
                        continue;
                    }
                }
            }
            let outcome = apply_one(&mut client, op).await;
            if let Err(SyncError::Auth(_)) | Err(SyncError::Network(_)) = &outcome {
                connection_error = Some(
                    outcome
                        .as_ref()
                        .err()
                        .map(ToString::to_string)
                        .unwrap_or_default(),
                );
            }
            results.push(OpApplyResult {
                op_id: op.id,
                result: outcome,
            });
        }
        client.logout().await;
        results
    }

    async fn send(
        &self,
        account: &Account,
        secret: &Secret,
        from: &str,
        recipients: &[String],
        raw: &[u8],
    ) -> SyncResult<Vec<String>> {
        let credentials = smtp_credentials(account, secret)?;
        send_raw_message(&account.smtp, &credentials, from, recipients, raw)
            .await
            .map_err(SyncError::from_protocol)
    }

    async fn save_sent_copy(
        &self,
        account: &Account,
        secret: &Secret,
        raw: &[u8],
    ) -> SyncResult<()> {
        let credentials = imap_credentials(account, secret)?;
        let mut client = ImapClient::connect(&account.imap, &credentials)
            .await
            .map_err(SyncError::from_protocol)?;
        let result = async {
            let list = client
                .list_mailboxes()
                .await
                .map_err(SyncError::from_protocol)?;
            let Some(sent) = list
                .into_iter()
                .find(|m| m.role == wbs_mail_domain::FolderRole::Sent)
            else {
                return Ok(());
            };
            client
                .append_message(&sent.name, raw, true)
                .await
                .map_err(SyncError::from_protocol)
        }
        .await;
        client.logout().await;
        result
    }
}

async fn sync_one_mailbox(
    client: &mut ImapClient,
    mailbox: &MailboxSyncRequest,
    request: &SyncRequest,
) -> SyncResult<MailboxSyncResult> {
    let selected = client
        .select(&mailbox.name)
        .await
        .map_err(SyncError::from_protocol)?;
    let uidvalidity = selected.uidvalidity;
    // UIDVALIDITY changed (or first sync): nothing cached under this validity is reusable.
    let known: HashSet<u32> = if mailbox.local_uidvalidity == Some(uidvalidity) {
        mailbox.known_uids.iter().copied().collect()
    } else {
        HashSet::new()
    };

    let all_uids = client
        .uid_search_all()
        .await
        .map_err(SyncError::from_protocol)?;
    let flag_updates: Vec<FlagUpdate> = if selected.exists > 0 && !all_uids.is_empty() {
        client
            .fetch_all_flags()
            .await
            .map_err(SyncError::from_protocol)?
            .into_iter()
            .map(|f| FlagUpdate {
                uid: f.uid,
                flags: f.flags,
                modseq: f.modseq,
            })
            .collect()
    } else {
        Vec::new()
    };

    let new_uids: Vec<u32> = all_uids
        .iter()
        .copied()
        .filter(|uid| !known.contains(uid))
        .collect();
    let mut new_messages: Vec<IncomingMessage> = Vec::new();
    if !new_uids.is_empty() {
        let headers = client
            .fetch_headers(&new_uids)
            .await
            .map_err(SyncError::from_protocol)?;
        let mut headers_by_uid: HashMap<u32, FetchedRaw> =
            headers.into_iter().map(|f| (f.uid, f)).collect();
        let mut candidates: Vec<(u32, u32)> = Vec::new();
        for uid in &new_uids {
            let Some(fetched) = headers_by_uid.remove(uid) else {
                continue;
            };
            let size = fetched
                .size
                .unwrap_or_else(|| fetched.raw.len().min(u32::MAX as usize) as u32);
            if let Some(incoming) = row_to_incoming(uidvalidity, &fetched, true) {
                if (size as usize) <= request.prefetch_max_bytes as usize {
                    candidates.push((*uid, size));
                }
                new_messages.push(incoming);
            }
        }

        // Prefetch full bodies for the newest small messages so the list and reader look complete.
        candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.0));
        candidates.truncate(request.prefetch_bodies);
        candidates.sort_by_key(|(uid, _)| *uid);
        if !candidates.is_empty() {
            let uids: Vec<u32> = candidates.iter().map(|(uid, _)| *uid).collect();
            let bodies = client
                .fetch_bodies(&uids)
                .await
                .map_err(SyncError::from_protocol)?;
            let mut by_uid: HashMap<u32, FetchedRaw> =
                bodies.into_iter().map(|f| (f.uid, f)).collect();
            for message in &mut new_messages {
                if let Some(fetched) = by_uid.remove(&message.uid)
                    && let Some(full) = row_to_incoming(uidvalidity, &fetched, false)
                {
                    *message = full;
                }
            }
        }
    }

    Ok(MailboxSyncResult {
        name: mailbox.name.clone(),
        uidvalidity,
        uidnext: selected.uidnext,
        highest_modseq: selected.highest_modseq,
        all_uids,
        flag_updates,
        new_messages,
    })
}

async fn apply_one(client: &mut ImapClient, op: &PendingOp) -> SyncResult<()> {
    match op.kind.as_str() {
        "seen" | "flagged" | "answered" => {
            let value = op.value.as_deref() != Some("0");
            client
                .store_flag(op.uid, &op.kind, value)
                .await
                .map_err(SyncError::from_protocol)
        }
        "move" => {
            let destination = op
                .value
                .as_deref()
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| {
                    SyncError::Invalid(format!("move operation {} has no destination", op.id))
                })?;
            client
                .move_uid(op.uid, destination)
                .await
                .map_err(SyncError::from_protocol)
        }
        "delete" => client
            .delete_uid(op.uid)
            .await
            .map_err(SyncError::from_protocol),
        other => Err(SyncError::Invalid(format!(
            "unknown pending operation kind: {other}"
        ))),
    }
}
