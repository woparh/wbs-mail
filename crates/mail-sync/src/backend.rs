//! The backend boundary between the sync engine and real/mock mail servers.

use async_trait::async_trait;
use wbs_mail_domain::{Account, IncomingMessage};
use wbs_mail_protocol::{FlagUpdate, RemoteMailbox, Secret};
use wbs_mail_store::PendingOp;

use crate::error::SyncResult;

/// One mailbox the engine wants synchronized in this pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailboxSyncRequest {
    pub name: String,
    /// UIDVALIDITY stored locally; `None` for a mailbox that was never synced.
    pub local_uidvalidity: Option<u32>,
    /// UIDs already cached locally (with or without body).
    pub known_uids: Vec<u32>,
}

/// Input of one `MailBackend::sync` call (all folders of one account).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncRequest {
    pub mailboxes: Vec<MailboxSyncRequest>,
    /// How many of the newest small new messages should be downloaded with bodies.
    pub prefetch_bodies: usize,
    /// Upper bound for automatic body prefetch (bytes).
    pub prefetch_max_bytes: u32,
}

/// Synchronization result for one mailbox.
#[derive(Debug, Clone)]
pub struct MailboxSyncResult {
    pub name: String,
    pub uidvalidity: u32,
    pub uidnext: Option<u32>,
    pub highest_modseq: Option<u64>,
    /// Every UID present on the server right now (for pruning).
    pub all_uids: Vec<u32>,
    /// Current flags of cached messages.
    pub flag_updates: Vec<FlagUpdate>,
    /// Messages that are not cached locally yet. Newest ones may already include bodies.
    pub new_messages: Vec<IncomingMessage>,
}

/// Aggregate result of one `MailBackend::sync` call. Per-folder failures are non-fatal.
#[derive(Debug, Clone, Default)]
pub struct SyncResponse {
    pub mailboxes: Vec<MailboxSyncResult>,
    /// `(mailbox name, error description)` for folders that could not be synchronized.
    pub errors: Vec<(String, String)>,
}

/// Result of applying one queued offline operation.
#[derive(Debug)]
pub struct OpApplyResult {
    pub op_id: i64,
    pub result: SyncResult<()>,
}

/// Transport used by [`crate::Engine`]. Implementations: `ImapBackend` (real servers) and
/// `MockBackend` (tests and the built-in demo).
#[async_trait]
pub trait MailBackend: Send + Sync {
    /// Lists selectable mailboxes with their canonical roles.
    async fn list_mailboxes(
        &self,
        account: &Account,
        secret: &Secret,
    ) -> SyncResult<Vec<RemoteMailbox>>;

    /// Synchronizes all requested folders. Opens at most one connection for the whole batch.
    async fn sync(
        &self,
        account: &Account,
        secret: &Secret,
        request: &SyncRequest,
    ) -> SyncResult<SyncResponse>;

    /// Downloads the full raw message (`BODY.PEEK[]`) for a header-only message.
    async fn fetch_body(
        &self,
        account: &Account,
        secret: &Secret,
        mailbox: &str,
        uid: u32,
    ) -> SyncResult<Vec<u8>>;

    /// Applies queued operations in order. Must return exactly one result per input operation.
    async fn apply_ops(
        &self,
        account: &Account,
        secret: &Secret,
        ops: &[PendingOp],
    ) -> Vec<OpApplyResult>;

    /// Sends a raw MIME message; returns accepted envelope recipients.
    async fn send(
        &self,
        account: &Account,
        secret: &Secret,
        from: &str,
        recipients: &[String],
        raw: &[u8],
    ) -> SyncResult<Vec<String>>;

    /// Stores a copy of a sent message in the account's Sent folder (best effort).
    async fn save_sent_copy(
        &self,
        account: &Account,
        secret: &Secret,
        raw: &[u8],
    ) -> SyncResult<()>;
}
