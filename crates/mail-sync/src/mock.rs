//! In-memory mail backend with the same semantics as the IMAP/SMTP backend.
//!
//! It is used by the engine tests and by the built-in desktop demo. Messages are stored as raw
//! RFC 5322 bytes and go through the same MIME parser as real messages, so the demo exercises
//! the production parsing path.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as BuilderAddress;
use wbs_mail_domain::{Account, FolderRole, IncomingMessage, MessageFlags};
use wbs_mail_protocol::{FlagUpdate, RemoteMailbox, Secret, parse_message};
use wbs_mail_store::PendingOp;

use crate::backend::{
    MailBackend, MailboxSyncRequest, MailboxSyncResult, OpApplyResult, SyncRequest, SyncResponse,
};
use crate::error::{SyncError, SyncResult};

/// Specification of a synthetic RFC 5322 message for mock mailboxes and tests.
#[derive(Debug, Clone)]
pub struct RawEmailSpec<'a> {
    pub from_name: &'a str,
    pub from_email: &'a str,
    pub to_name: &'a str,
    pub to_email: &'a str,
    pub subject: &'a str,
    pub date_epoch: i64,
    pub text: &'a str,
    pub html: Option<&'a str>,
    /// `(filename, mime, bytes)`
    pub attachment: Option<(&'a str, &'a str, &'a [u8])>,
    pub message_id: &'a str,
    pub in_reply_to: Option<&'a str>,
    pub references: &'a [&'a str],
}

/// Builds raw RFC 5322 bytes (with proper MIME encoding) for mock data.
pub fn raw_email(spec: &RawEmailSpec<'_>) -> Vec<u8> {
    let from = if spec.from_name.is_empty() {
        BuilderAddress::new_address(None::<String>, spec.from_email.to_string())
    } else {
        BuilderAddress::new_address(
            Some(spec.from_name.to_string()),
            spec.from_email.to_string(),
        )
    };
    let to = if spec.to_name.is_empty() {
        BuilderAddress::new_address(None::<String>, spec.to_email.to_string())
    } else {
        BuilderAddress::new_address(Some(spec.to_name.to_string()), spec.to_email.to_string())
    };
    let mut builder = MessageBuilder::new()
        .from(from)
        .to(to)
        .subject(spec.subject)
        .date(spec.date_epoch)
        .message_id(spec.message_id)
        .text_body(spec.text);
    if let Some(html) = spec.html {
        builder = builder.html_body(html);
    }
    if let Some((filename, mime, bytes)) = spec.attachment {
        builder = builder.attachment(mime, filename, bytes.to_vec());
    }
    if let Some(irt) = spec.in_reply_to {
        builder = builder.in_reply_to(irt);
    }
    if !spec.references.is_empty() {
        builder = builder.references(spec.references.to_vec());
    }
    builder.write_to_vec().unwrap_or_default()
}

#[derive(Debug, Clone)]
struct MockMessage {
    uid: u32,
    flags: MessageFlags,
    internal_date: DateTime<Utc>,
    raw: Vec<u8>,
}

#[derive(Debug, Clone)]
struct MockMailbox {
    name: String,
    #[allow(dead_code)]
    role: FolderRole,
    uidvalidity: u32,
    next_uid: u32,
    messages: Vec<MockMessage>,
}

#[derive(Debug, Clone)]
struct MockAccount {
    mailboxes: Vec<MockMailbox>,
}

impl MockAccount {
    fn mailbox(&self, name: &str) -> Option<&MockMailbox> {
        self.mailboxes.iter().find(|m| m.name == name)
    }

    fn mailbox_mut(&mut self, name: &str) -> Option<&mut MockMailbox> {
        self.mailboxes.iter_mut().find(|m| m.name == name)
    }
}

#[derive(Debug, Default)]
struct MockState {
    accounts: HashMap<String, MockAccount>,
    offline: bool,
    fail_next_send: Option<String>,
    fail_flag_ops: bool,
}

/// In-memory backend. Cloneable state is shared through an `Arc`, see [`MockBackend::handle`].
#[derive(Debug, Default)]
pub struct MockBackend {
    state: Mutex<MockState>,
}

impl MockBackend {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> SyncResult<MutexGuard<'_, MockState>> {
        self.state
            .lock()
            .map_err(|_| SyncError::Backend("mock backend lock poisoned".into()))
    }

    /// Simulates loss of connectivity for every backend call.
    pub fn set_offline(&self, offline: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.offline = offline;
        }
    }

    pub fn is_offline(&self) -> bool {
        self.state.lock().map(|s| s.offline).unwrap_or(false)
    }

    /// Makes the next `send` fail with a permanent server error (consumed once).
    pub fn fail_next_send(&self, message: &str) {
        if let Ok(mut state) = self.state.lock() {
            state.fail_next_send = Some(message.to_string());
        }
    }

    /// Makes every flag operation fail with a server error (for replay failure tests).
    pub fn set_fail_flag_ops(&self, fail: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.fail_flag_ops = fail;
        }
    }

    /// Registers an account with the given mailboxes (UIDVALIDITY is deterministic per index).
    pub fn insert_account(&self, account_id: &str, mailboxes: &[(&str, FolderRole)]) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let entry = state
            .accounts
            .entry(account_id.to_string())
            .or_insert_with(|| MockAccount {
                mailboxes: Vec::new(),
            });
        for (index, (name, role)) in mailboxes.iter().enumerate() {
            if entry.mailbox(name).is_none() {
                entry.mailboxes.push(MockMailbox {
                    name: (*name).to_string(),
                    role: *role,
                    uidvalidity: 8100 + index as u32,
                    next_uid: 1,
                    messages: Vec::new(),
                });
            }
        }
    }

    /// Appends a raw message to a mailbox; assigns the next UID. Returns `None` for unknown
    /// accounts or mailboxes.
    pub fn push_message(
        &self,
        account_id: &str,
        mailbox_name: &str,
        raw: Vec<u8>,
        flags: MessageFlags,
        internal_date: DateTime<Utc>,
    ) -> Option<u32> {
        let mut state = self.state.lock().ok()?;
        let account = state.accounts.get_mut(account_id)?;
        let mailbox = account.mailbox_mut(mailbox_name)?;
        let uid = mailbox.next_uid;
        mailbox.next_uid += 1;
        mailbox.messages.push(MockMessage {
            uid,
            flags,
            internal_date,
            raw,
        });
        Some(uid)
    }

    /// Simulates a server-side mailbox rebuild: all messages are dropped, UIDs restart at 1
    /// and UIDVALIDITY gets a new value.
    pub fn reset_mailbox(
        &self,
        account_id: &str,
        mailbox_name: &str,
        new_uidvalidity: u32,
    ) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        let Some(mailbox) = state
            .accounts
            .get_mut(account_id)
            .and_then(|a| a.mailbox_mut(mailbox_name))
        else {
            return false;
        };
        mailbox.messages.clear();
        mailbox.next_uid = 1;
        mailbox.uidvalidity = new_uidvalidity;
        true
    }

    /// Removes a message as if it was deleted on the server.
    pub fn remove_message(&self, account_id: &str, mailbox_name: &str, uid: u32) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        let Some(mailbox) = state
            .accounts
            .get_mut(account_id)
            .and_then(|a| a.mailbox_mut(mailbox_name))
        else {
            return false;
        };
        let before = mailbox.messages.len();
        mailbox.messages.retain(|m| m.uid != uid);
        mailbox.messages.len() != before
    }

    /// Changes flags as if they were changed by another client.
    pub fn set_flags(
        &self,
        account_id: &str,
        mailbox_name: &str,
        uid: u32,
        flags: MessageFlags,
    ) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        let Some(message) = state
            .accounts
            .get_mut(account_id)
            .and_then(|a| a.mailbox_mut(mailbox_name))
            .and_then(|m| m.messages.iter_mut().find(|m| m.uid == uid))
        else {
            return false;
        };
        message.flags = flags;
        true
    }

    pub fn message_flags(
        &self,
        account_id: &str,
        mailbox_name: &str,
        uid: u32,
    ) -> Option<MessageFlags> {
        let state = self.state.lock().ok()?;
        state
            .accounts
            .get(account_id)?
            .mailbox(mailbox_name)?
            .messages
            .iter()
            .find(|m| m.uid == uid)
            .map(|m| m.flags)
    }

    /// Number of messages currently in a mock mailbox.
    pub fn mailbox_count(&self, account_id: &str, mailbox_name: &str) -> Option<usize> {
        let state = self.state.lock().ok()?;
        Some(
            state
                .accounts
                .get(account_id)?
                .mailbox(mailbox_name)?
                .messages
                .len(),
        )
    }

    pub fn mailbox_names(&self, account_id: &str) -> Vec<String> {
        let Ok(state) = self.state.lock() else {
            return Vec::new();
        };
        state
            .accounts
            .get(account_id)
            .map(|a| a.mailboxes.iter().map(|m| m.name.clone()).collect())
            .unwrap_or_default()
    }

    /// UIDs currently stored in a mock mailbox, ascending.
    pub fn uids(&self, account_id: &str, mailbox_name: &str) -> Vec<u32> {
        let Ok(state) = self.state.lock() else {
            return Vec::new();
        };
        state
            .accounts
            .get(account_id)
            .and_then(|a| a.mailbox(mailbox_name))
            .map(|m| m.messages.iter().map(|m| m.uid).collect())
            .unwrap_or_default()
    }
}

fn incoming_from_raw(
    uid: u32,
    uidvalidity: u32,
    raw: &[u8],
    flags: MessageFlags,
    internal_date: DateTime<Utc>,
    header_only: bool,
) -> Option<IncomingMessage> {
    let parsed = parse_message(raw, header_only).ok()?;
    Some(IncomingMessage {
        parsed,
        uid,
        uidvalidity,
        flags,
        size_bytes: raw.len().min(u32::MAX as usize) as u32,
        internal_date: Some(internal_date),
        modseq: None,
        has_body: !header_only,
    })
}

fn mock_mailbox_result(
    mailbox: &MockMailbox,
    request_for_mailbox: &MailboxSyncRequest,
    request: &SyncRequest,
) -> MailboxSyncResult {
    let uidvalidity = mailbox.uidvalidity;
    let known: Vec<u32> = if request_for_mailbox.local_uidvalidity == Some(uidvalidity) {
        request_for_mailbox.known_uids.clone()
    } else {
        Vec::new()
    };
    let all_uids: Vec<u32> = mailbox.messages.iter().map(|m| m.uid).collect();
    let flag_updates: Vec<FlagUpdate> = mailbox
        .messages
        .iter()
        .map(|m| FlagUpdate {
            uid: m.uid,
            flags: m.flags,
            modseq: None,
        })
        .collect();

    let mut new_messages: Vec<IncomingMessage> = Vec::new();
    let mut candidates: Vec<u32> = Vec::new();
    for message in &mailbox.messages {
        if known.contains(&message.uid) {
            continue;
        }
        let Some(incoming) = incoming_from_raw(
            message.uid,
            uidvalidity,
            &message.raw,
            message.flags,
            message.internal_date,
            true,
        ) else {
            continue;
        };
        if message.raw.len() <= request.prefetch_max_bytes as usize {
            candidates.push(message.uid);
        }
        new_messages.push(incoming);
    }
    candidates.sort_unstable_by(|a, b| b.cmp(a));
    candidates.truncate(request.prefetch_bodies);
    for message in &mailbox.messages {
        if !candidates.contains(&message.uid) {
            continue;
        }
        if let Some(slot) = new_messages.iter_mut().find(|m| m.uid == message.uid)
            && let Some(full) = incoming_from_raw(
                message.uid,
                uidvalidity,
                &message.raw,
                message.flags,
                message.internal_date,
                false,
            )
        {
            *slot = full;
        }
    }

    let uidnext = mailbox.next_uid;
    MailboxSyncResult {
        name: mailbox.name.clone(),
        uidvalidity,
        uidnext: Some(uidnext),
        highest_modseq: None,
        all_uids,
        flag_updates,
        new_messages,
    }
}

#[async_trait]
impl MailBackend for MockBackend {
    async fn list_mailboxes(
        &self,
        account: &Account,
        _secret: &Secret,
    ) -> SyncResult<Vec<RemoteMailbox>> {
        let state = self.lock()?;
        if state.offline {
            return Err(SyncError::Network("mock backend is offline".into()));
        }
        let mock_account = state.accounts.get(&account.id).ok_or_else(|| {
            SyncError::NotFound(format!("mock account {} is not seeded", account.id))
        })?;
        Ok(mock_account
            .mailboxes
            .iter()
            .map(|m| RemoteMailbox {
                name: m.name.clone(),
                role: m.role,
                delimiter: Some("/".into()),
            })
            .collect())
    }

    async fn sync(
        &self,
        account: &Account,
        _secret: &Secret,
        request: &SyncRequest,
    ) -> SyncResult<SyncResponse> {
        let state = self.lock()?;
        if state.offline {
            return Err(SyncError::Network("mock backend is offline".into()));
        }
        let mock_account = state.accounts.get(&account.id).ok_or_else(|| {
            SyncError::NotFound(format!("mock account {} is not seeded", account.id))
        })?;
        let mut response = SyncResponse::default();
        for mailbox_request in &request.mailboxes {
            match mock_account.mailbox(&mailbox_request.name) {
                Some(mailbox) => {
                    response
                        .mailboxes
                        .push(mock_mailbox_result(mailbox, mailbox_request, request))
                }
                None => response.errors.push((
                    mailbox_request.name.clone(),
                    "mailbox does not exist on the server".into(),
                )),
            }
        }
        Ok(response)
    }

    async fn fetch_body(
        &self,
        account: &Account,
        _secret: &Secret,
        mailbox: &str,
        uid: u32,
    ) -> SyncResult<Vec<u8>> {
        let state = self.lock()?;
        if state.offline {
            return Err(SyncError::Network("mock backend is offline".into()));
        }
        let message = state
            .accounts
            .get(&account.id)
            .and_then(|a| a.mailbox(mailbox))
            .and_then(|m| m.messages.iter().find(|m| m.uid == uid))
            .ok_or_else(|| SyncError::NotFound(format!("message UID {uid} is not in {mailbox}")))?;
        Ok(message.raw.clone())
    }

    async fn apply_ops(
        &self,
        account: &Account,
        _secret: &Secret,
        ops: &[PendingOp],
    ) -> Vec<OpApplyResult> {
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(_) => {
                return ops
                    .iter()
                    .map(|op| OpApplyResult {
                        op_id: op.id,
                        result: Err(SyncError::Backend("mock backend lock poisoned".into())),
                    })
                    .collect();
            }
        };
        let offline = state.offline;
        let fail_flags = state.fail_flag_ops;
        let mut results = Vec::with_capacity(ops.len());
        for op in ops {
            let outcome = if offline {
                Err(SyncError::Network("mock backend is offline".into()))
            } else {
                apply_mock_op(&mut state, &account.id, op, fail_flags)
            };
            results.push(OpApplyResult {
                op_id: op.id,
                result: outcome,
            });
        }
        results
    }

    async fn send(
        &self,
        account: &Account,
        _secret: &Secret,
        _from: &str,
        recipients: &[String],
        raw: &[u8],
    ) -> SyncResult<Vec<String>> {
        let mut state = self.lock()?;
        if state.offline {
            return Err(SyncError::Network("mock backend is offline".into()));
        }
        if let Some(message) = state.fail_next_send.take() {
            return Err(SyncError::Backend(message));
        }
        // Simulate the server-side Sent copy.
        if let Some(mock_account) = state.accounts.get_mut(&account.id)
            && let Some(sent) = mock_account
                .mailboxes
                .iter_mut()
                .find(|m| m.role == FolderRole::Sent)
        {
            let uid = sent.next_uid;
            sent.next_uid += 1;
            sent.messages.push(MockMessage {
                uid,
                flags: MessageFlags {
                    seen: true,
                    ..Default::default()
                },
                internal_date: Utc::now(),
                raw: raw.to_vec(),
            });
        }
        Ok(recipients.to_vec())
    }

    async fn save_sent_copy(
        &self,
        _account: &Account,
        _secret: &Secret,
        _raw: &[u8],
    ) -> SyncResult<()> {
        // The Sent copy is recorded atomically by `send` above.
        Ok(())
    }
}

fn apply_mock_op(
    state: &mut MockState,
    account_id: &str,
    op: &PendingOp,
    fail_flags: bool,
) -> SyncResult<()> {
    let Some(account) = state.accounts.get_mut(account_id) else {
        return Err(SyncError::NotFound(format!(
            "mock account {account_id} is not seeded"
        )));
    };
    match op.kind.as_str() {
        "seen" | "flagged" | "answered" => {
            if fail_flags {
                return Err(SyncError::Backend("mock flag operation failed".into()));
            }
            let value = op.value.as_deref() != Some("0");
            let Some(message) = account
                .mailbox_mut(&op.mailbox_name)
                .and_then(|m| m.messages.iter_mut().find(|m| m.uid == op.uid))
            else {
                // The message is already gone: the operation is moot.
                return Ok(());
            };
            match op.kind.as_str() {
                "seen" => message.flags.seen = value,
                "flagged" => message.flags.flagged = value,
                _ => message.flags.answered = value,
            }
            Ok(())
        }
        "move" => {
            let destination = op
                .value
                .clone()
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| {
                    SyncError::Invalid(format!("move operation {} has no destination", op.id))
                })?;
            if account.mailbox(&destination).is_none() {
                return Err(SyncError::Backend(format!(
                    "destination mailbox {destination:?} does not exist"
                )));
            }
            let taken = account.mailbox_mut(&op.mailbox_name).and_then(|source| {
                let index = source.messages.iter().position(|m| m.uid == op.uid)?;
                Some(source.messages.remove(index))
            });
            let Some(mut moved) = taken else {
                // Already moved or deleted.
                return Ok(());
            };
            // A moved message gets a new UID in the destination mailbox. Label-style folders
            // (Gmail's "All Mail") already hold a copy of the same message: the server keeps a
            // single copy, so the stale one is replaced instead of creating a duplicate.
            let dest = account.mailbox_mut(&destination).ok_or_else(|| {
                SyncError::Backend(format!("destination mailbox {destination:?} vanished"))
            })?;
            dest.messages.retain(|existing| existing.raw != moved.raw);
            moved.uid = dest.next_uid;
            dest.next_uid += 1;
            dest.messages.push(moved);
            Ok(())
        }
        "delete" => {
            if let Some(source) = account.mailbox_mut(&op.mailbox_name) {
                source.messages.retain(|m| m.uid != op.uid);
            }
            Ok(())
        }
        other => Err(SyncError::Invalid(format!(
            "unknown pending operation kind: {other}"
        ))),
    }
}
