//! Local-first SQLite cache for WBS Mail.
//!
//! The store is the single source of truth for what the UI shows. It keeps
//! account metadata, folder sync state, message summaries and bodies, thread ids,
//! a full-text index, pending offline operations and the outgoing outbox.
//! Secrets are never stored here.

mod accounts;
mod actions;
mod inbox;
mod messages;

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;
use thiserror::Error;

pub use actions::{FlagChange, OutboxItem, PendingOp};
pub use messages::{InlineAttachment, PlacementState, UpsertOutcome};

const SCHEMA_VERSION: i64 = 1;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("migration error: {0}")]
    Migration(String),
    #[error("invalid data: {0}")]
    Invalid(String),
}

pub type StoreResult<T> = Result<T, StoreError>;

/// SQLite-backed local mail cache.
pub struct Store {
    pub(crate) conn: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> StoreResult<Self> {
        let conn = Connection::open(path)?;
        Self::from_conn(conn)
    }

    pub fn open_in_memory() -> StoreResult<Self> {
        let conn = Connection::open_in_memory()?;
        Self::from_conn(conn)
    }

    fn from_conn(conn: Connection) -> StoreResult<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        migrate(&conn)?;
        Ok(Self { conn })
    }

    /// Schema version currently stored in `PRAGMA user_version`.
    pub fn schema_version(&self) -> StoreResult<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    /// Testing helper: access the underlying connection for invariants.
    pub fn connection(&self) -> &Connection {
        &self.conn
    }
}

fn migrate(conn: &Connection) -> StoreResult<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if current > SCHEMA_VERSION {
        return Err(StoreError::Migration(format!(
            "database schema v{current} is newer than supported v{SCHEMA_VERSION}"
        )));
    }
    if current == 0 {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(SCHEMA_V1)
            .map_err(|e| StoreError::Migration(e.to_string()))?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
    }
    Ok(())
}

const SCHEMA_V1: &str = r#"
CREATE TABLE accounts (
    id              TEXT PRIMARY KEY,
    email           TEXT NOT NULL,
    display_name    TEXT NOT NULL,
    provider        TEXT NOT NULL,
    color           TEXT NOT NULL,
    imap_host       TEXT NOT NULL,
    imap_port       INTEGER NOT NULL,
    imap_security   TEXT NOT NULL,
    smtp_host       TEXT NOT NULL,
    smtp_port       INTEGER NOT NULL,
    smtp_security   TEXT NOT NULL,
    username        TEXT NOT NULL,
    smtp_username   TEXT,
    auth_kind       TEXT NOT NULL,
    created_at      TEXT NOT NULL
);

CREATE TABLE mailboxes (
    id              TEXT PRIMARY KEY,
    account_id      TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    name            TEXT NOT NULL,
    role            TEXT NOT NULL,
    unread_count    INTEGER NOT NULL DEFAULT 0,
    total_count     INTEGER NOT NULL DEFAULT 0,
    uidvalidity     INTEGER,
    uidnext         INTEGER,
    highest_modseq  INTEGER,
    last_synced_at  TEXT,
    UNIQUE(account_id, name)
);

CREATE TABLE messages (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id          TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    message_id_header   TEXT,
    in_reply_to         TEXT,
    references_json     TEXT NOT NULL DEFAULT '[]',
    thread_id           TEXT,
    subject             TEXT NOT NULL DEFAULT '',
    from_name           TEXT,
    from_email          TEXT NOT NULL DEFAULT '',
    to_json             TEXT NOT NULL DEFAULT '[]',
    cc_json             TEXT NOT NULL DEFAULT '[]',
    bcc_json            TEXT NOT NULL DEFAULT '[]',
    reply_to_json       TEXT,
    date_epoch          INTEGER NOT NULL,
    snippet             TEXT NOT NULL DEFAULT '',
    body_text           TEXT,
    body_html           TEXT,
    has_attachments     INTEGER NOT NULL DEFAULT 0,
    attachment_count    INTEGER NOT NULL DEFAULT 0,
    size_bytes          INTEGER NOT NULL DEFAULT 0,
    raw_sha256          TEXT NOT NULL,
    has_body            INTEGER NOT NULL DEFAULT 0,
    updated_at          TEXT NOT NULL,
    UNIQUE(account_id, message_id_header),
    UNIQUE(account_id, raw_sha256)
);
CREATE INDEX idx_messages_account_thread ON messages(account_id, thread_id);
CREATE INDEX idx_messages_date ON messages(date_epoch DESC, id DESC);

CREATE TABLE folder_messages (
    message_id      INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    account_id      TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    mailbox_id      TEXT NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE,
    uidvalidity     INTEGER NOT NULL,
    uid             INTEGER NOT NULL,
    seen            INTEGER NOT NULL DEFAULT 0,
    flagged         INTEGER NOT NULL DEFAULT 0,
    answered        INTEGER NOT NULL DEFAULT 0,
    draft           INTEGER NOT NULL DEFAULT 0,
    deleted         INTEGER NOT NULL DEFAULT 0,
    forwarded       INTEGER NOT NULL DEFAULT 0,
    size_bytes      INTEGER NOT NULL DEFAULT 0,
    internal_date   TEXT,
    modseq          INTEGER,
    PRIMARY KEY (mailbox_id, uidvalidity, uid)
);
CREATE INDEX idx_folder_messages_message ON folder_messages(message_id);
CREATE INDEX idx_folder_messages_account ON folder_messages(account_id);

CREATE TABLE attachments (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id  INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    filename    TEXT NOT NULL,
    mime        TEXT NOT NULL,
    size_bytes  INTEGER NOT NULL DEFAULT 0,
    content_id  TEXT,
    is_inline   INTEGER NOT NULL DEFAULT 0,
    data        BLOB
);
CREATE INDEX idx_attachments_message ON attachments(message_id);

CREATE TABLE pending_ops (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id  TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    mailbox_id  TEXT NOT NULL,
    uidvalidity INTEGER NOT NULL,
    uid         INTEGER NOT NULL,
    kind        TEXT NOT NULL,
    value       TEXT,
    created_at  TEXT NOT NULL
);
CREATE INDEX idx_pending_ops_account ON pending_ops(account_id);

CREATE TABLE outbox (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id      TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    raw_mime        BLOB NOT NULL,
    from_addr       TEXT NOT NULL,
    to_addrs_json   TEXT NOT NULL,
    cc_addrs_json   TEXT NOT NULL DEFAULT '[]',
    bcc_addrs_json  TEXT NOT NULL DEFAULT '[]',
    subject         TEXT NOT NULL,
    body_preview    TEXT NOT NULL DEFAULT '',
    status          TEXT NOT NULL DEFAULT 'queued',
    attempts        INTEGER NOT NULL DEFAULT 0,
    last_error      TEXT,
    created_at      TEXT NOT NULL,
    sent_at         TEXT
);

CREATE VIRTUAL TABLE message_fts USING fts5(
    subject,
    body_text,
    from_name,
    from_email,
    to_emails,
    tokenize = 'unicode61 remove_diacritics 2'
);
"#;
