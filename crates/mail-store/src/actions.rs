//! Local actions: flags, pending offline operations, archive/trash moves and the outbox.

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, params};
use wbs_mail_domain::{AccountId, Address, MailboxId};

use crate::Store;
use crate::StoreResult;
use crate::accounts::cleanup_orphans;
use crate::messages::now_rfc3339;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagChange {
    Seen,
    Flagged,
    Answered,
}

impl FlagChange {
    fn kind(self) -> &'static str {
        match self {
            Self::Seen => "seen",
            Self::Flagged => "flagged",
            Self::Answered => "answered",
        }
    }
}

/// A change made locally that still has to be replayed against the IMAP server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingOp {
    pub id: i64,
    pub account_id: AccountId,
    pub mailbox_id: MailboxId,
    pub mailbox_name: String,
    pub uidvalidity: u32,
    pub uid: u32,
    /// One of: `seen`, `flagged`, `answered`, `move`, `delete`.
    pub kind: String,
    /// `"1"` / `"0"` for flag changes, destination mailbox name for `move`.
    pub value: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OutboxItem {
    pub id: i64,
    pub account_id: AccountId,
    /// Raw RFC 5322 bytes; never serialized to UI clients.
    #[serde(skip)]
    pub raw_mime: Vec<u8>,
    pub from_addr: String,
    pub to_addrs: Vec<String>,
    pub cc_addrs: Vec<String>,
    pub bcc_addrs: Vec<String>,
    pub subject: String,
    pub body_preview: String,
    pub status: String,
    pub attempts: u32,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl Store {
    /// Updates a flag locally and queues the matching IMAP operation.
    pub fn set_flag_local(
        &self,
        message_id: i64,
        mailbox_id: &str,
        change: FlagChange,
        value: bool,
    ) -> StoreResult<Option<PendingOp>> {
        let placement: Option<(String, u32, u32, String)> = self
            .conn
            .query_row(
                "SELECT account_id, uidvalidity, uid, mailbox_id FROM folder_messages
                 WHERE message_id = ?1 AND mailbox_id = ?2",
                params![message_id, mailbox_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((account_id, uidvalidity, uid, mailbox_id)) = placement else {
            return Ok(None);
        };
        let tx = self.conn.unchecked_transaction()?;
        let column = change.kind(); // trusted static string from the enum
        tx.execute(
            &format!(
                "UPDATE folder_messages SET {column} = ?1 WHERE message_id = ?2 AND mailbox_id = ?3"
            ),
            params![i64::from(value), message_id, mailbox_id],
        )?;
        let value_text = if value { "1" } else { "0" };
        tx.execute(
            "INSERT INTO pending_ops (account_id, mailbox_id, uidvalidity, uid, kind, value, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![account_id, mailbox_id, uidvalidity, uid, column, value_text, now_rfc3339()],
        )?;
        let op_id = tx.last_insert_rowid();
        tx.commit()?;
        self.refresh_mailbox_counts(&mailbox_id)?;
        Ok(self.get_pending_op(op_id)?)
    }

    fn get_pending_op(&self, id: i64) -> StoreResult<Option<PendingOp>> {
        Ok(self
            .conn
            .query_row(
                "SELECT p.id, p.account_id, p.mailbox_id, COALESCE(mb.name, ''), p.uidvalidity, p.uid,
                        p.kind, p.value, p.created_at
                 FROM pending_ops p LEFT JOIN mailboxes mb ON mb.id = p.mailbox_id
                 WHERE p.id = ?1",
                params![id],
                pending_from_row,
            )
            .optional()?)
    }

    /// Pending operations for an account, oldest first.
    pub fn list_pending_ops(&self, account_id: &str) -> StoreResult<Vec<PendingOp>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.account_id, p.mailbox_id, COALESCE(mb.name, ''), p.uidvalidity, p.uid,
                    p.kind, p.value, p.created_at
             FROM pending_ops p LEFT JOIN mailboxes mb ON mb.id = p.mailbox_id
             WHERE p.account_id = ?1 ORDER BY p.id ASC",
        )?;
        let rows = stmt.query_map(params![account_id], pending_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn remove_pending_op(&self, id: i64) -> StoreResult<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM pending_ops WHERE id = ?1", params![id])?
            > 0)
    }

    pub fn count_pending_ops(&self, account_id: Option<&str>) -> StoreResult<u32> {
        let count: i64 = match account_id {
            Some(id) => self.conn.query_row(
                "SELECT COUNT(*) FROM pending_ops WHERE account_id = ?1",
                params![id],
                |r| r.get(0),
            )?,
            None => self
                .conn
                .query_row("SELECT COUNT(*) FROM pending_ops", [], |r| r.get(0))?,
        };
        Ok(count.max(0) as u32)
    }

    /// Moves a message locally to another cached mailbox and queues `UID MOVE`.
    /// The destination folder view is refreshed by the next sync, because the new UID
    /// is assigned by the server.
    pub fn move_message_local(
        &self,
        message_id: i64,
        source_mailbox_id: &str,
        destination_mailbox_id: &str,
    ) -> StoreResult<Option<PendingOp>> {
        if source_mailbox_id == destination_mailbox_id {
            return Ok(None);
        }
        let source: Option<(String, u32, u32)> = self
            .conn
            .query_row(
                "SELECT account_id, uidvalidity, uid FROM folder_messages
                 WHERE message_id = ?1 AND mailbox_id = ?2",
                params![message_id, source_mailbox_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((account_id, uidvalidity, uid)) = source else {
            return Ok(None);
        };
        let destination: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT name, account_id FROM mailboxes WHERE id = ?1",
                params![destination_mailbox_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((destination_name, destination_account)) = destination else {
            return Err(crate::StoreError::Invalid(format!(
                "destination mailbox {destination_mailbox_id} not found"
            )));
        };
        if destination_account != account_id {
            return Err(crate::StoreError::Invalid(
                "cannot move a message between different accounts".into(),
            ));
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM folder_messages WHERE message_id = ?1 AND mailbox_id = ?2",
            params![message_id, source_mailbox_id],
        )?;
        tx.execute(
            "INSERT INTO pending_ops (account_id, mailbox_id, uidvalidity, uid, kind, value, created_at)
             VALUES (?1, ?2, ?3, ?4, 'move', ?5, ?6)",
            params![account_id, source_mailbox_id, uidvalidity, uid, destination_name, now_rfc3339()],
        )?;
        let op_id = tx.last_insert_rowid();
        cleanup_orphans(&tx, &account_id)?;
        tx.commit()?;
        self.refresh_mailbox_counts(source_mailbox_id)?;
        self.refresh_mailbox_counts(destination_mailbox_id)?;
        self.get_pending_op(op_id)
    }

    /// Permanently deletes a placement locally and queues `\Deleted` + `EXPUNGE`.
    pub fn delete_placement_local(
        &self,
        message_id: i64,
        source_mailbox_id: &str,
    ) -> StoreResult<Option<PendingOp>> {
        let source: Option<(String, u32, u32)> = self
            .conn
            .query_row(
                "SELECT account_id, uidvalidity, uid FROM folder_messages
                 WHERE message_id = ?1 AND mailbox_id = ?2",
                params![message_id, source_mailbox_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((account_id, uidvalidity, uid)) = source else {
            return Ok(None);
        };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM folder_messages WHERE message_id = ?1 AND mailbox_id = ?2",
            params![message_id, source_mailbox_id],
        )?;
        tx.execute(
            "INSERT INTO pending_ops (account_id, mailbox_id, uidvalidity, uid, kind, value, created_at)
             VALUES (?1, ?2, ?3, ?4, 'delete', NULL, ?5)",
            params![account_id, source_mailbox_id, uidvalidity, uid, now_rfc3339()],
        )?;
        let op_id = tx.last_insert_rowid();
        cleanup_orphans(&tx, &account_id)?;
        tx.commit()?;
        self.refresh_mailbox_counts(source_mailbox_id)?;
        self.get_pending_op(op_id)
    }

    // ----- Outbox -----

    #[allow(clippy::too_many_arguments)]
    pub fn enqueue_outbox(
        &self,
        account_id: &str,
        raw_mime: &[u8],
        from_addr: &str,
        to: &[Address],
        cc: &[Address],
        bcc: &[Address],
        subject: &str,
        body_preview: &str,
    ) -> StoreResult<i64> {
        let to_json: Vec<String> = to.iter().map(|a| a.email.clone()).collect();
        let cc_json: Vec<String> = cc.iter().map(|a| a.email.clone()).collect();
        let bcc_json: Vec<String> = bcc.iter().map(|a| a.email.clone()).collect();
        self.conn.execute(
            "INSERT INTO outbox (account_id, raw_mime, from_addr, to_addrs_json, cc_addrs_json, bcc_addrs_json,
                subject, body_preview, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                account_id,
                raw_mime,
                from_addr,
                serde_json::to_string(&to_json)?,
                serde_json::to_string(&cc_json)?,
                serde_json::to_string(&bcc_json)?,
                subject,
                body_preview,
                now_rfc3339(),
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list_outbox(&self, account_id: Option<&str>) -> StoreResult<Vec<OutboxItem>> {
        let sql = "SELECT id, account_id, raw_mime, from_addr, to_addrs_json, cc_addrs_json, bcc_addrs_json,
                          subject, body_preview, status, attempts, last_error, created_at
                   FROM outbox WHERE (?1 IS NULL OR account_id = ?1) AND status = 'queued'
                   ORDER BY id ASC";
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map(params![account_id], outbox_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn mark_outbox_sent(&self, id: i64) -> StoreResult<()> {
        self.conn.execute(
            "UPDATE outbox SET status = 'sent', sent_at = ?2, last_error = NULL WHERE id = ?1",
            params![id, now_rfc3339()],
        )?;
        Ok(())
    }

    /// Records a failed attempt; increments attempts and keeps the item queued.
    pub fn mark_outbox_failed(&self, id: i64, error: &str) -> StoreResult<()> {
        self.conn.execute(
            "UPDATE outbox SET attempts = attempts + 1, last_error = ?2 WHERE id = ?1",
            params![id, error],
        )?;
        Ok(())
    }

    pub fn delete_outbox_item(&self, id: i64) -> StoreResult<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM outbox WHERE id = ?1", params![id])?
            > 0)
    }
}

fn pending_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PendingOp> {
    let created: String = row.get(8)?;
    Ok(PendingOp {
        id: row.get(0)?,
        account_id: row.get(1)?,
        mailbox_id: row.get(2)?,
        mailbox_name: row.get(3)?,
        uidvalidity: row.get(4)?,
        uid: row.get(5)?,
        kind: row.get(6)?,
        value: row.get(7)?,
        created_at: DateTime::parse_from_rfc3339(&created)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
    })
}

fn outbox_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<OutboxItem> {
    let created: String = row.get(12)?;
    let parse_list = |idx: usize| -> Vec<String> {
        row.get::<_, String>(idx)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
            .unwrap_or_default()
    };
    Ok(OutboxItem {
        id: row.get(0)?,
        account_id: row.get(1)?,
        raw_mime: row.get(2)?,
        from_addr: row.get(3)?,
        to_addrs: parse_list(4),
        cc_addrs: parse_list(5),
        bcc_addrs: parse_list(6),
        subject: row.get(7)?,
        body_preview: row.get(8)?,
        status: row.get(9)?,
        attempts: row.get::<_, i64>(10)?.max(0) as u32,
        last_error: row.get(11)?,
        created_at: DateTime::parse_from_rfc3339(&created)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
    })
}
