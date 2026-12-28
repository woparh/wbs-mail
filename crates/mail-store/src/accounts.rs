//! Account and mailbox persistence.

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, Row, params};
use sha2::{Digest, Sha256};
use wbs_mail_domain::{
    Account, AccountOverview, AuthKind, ConnectionSecurity, FolderRole, Mailbox, ProviderKind,
    ServerConfig,
};

use crate::{Store, StoreResult};

fn hex_short(input: &str, bytes: usize) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    digest
        .iter()
        .take(bytes)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Deterministic local mailbox id from account and IMAP mailbox name.
pub fn mailbox_id(account_id: &str, name: &str) -> String {
    format!(
        "mbx_{}",
        hex_short(&format!("{account_id}\u{1f}{name}"), 10)
    )
}

fn parse_dt(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

fn security_from_str(value: &str) -> ConnectionSecurity {
    if value == "start_tls" {
        ConnectionSecurity::StartTls
    } else {
        ConnectionSecurity::Tls
    }
}

fn security_as_str(value: ConnectionSecurity) -> &'static str {
    match value {
        ConnectionSecurity::Tls => "tls",
        ConnectionSecurity::StartTls => "start_tls",
    }
}

fn auth_from_str(value: &str) -> AuthKind {
    if value == "oauth2" {
        AuthKind::OAuth2
    } else {
        AuthKind::AppPassword
    }
}

fn auth_as_str(value: AuthKind) -> &'static str {
    match value {
        AuthKind::AppPassword => "app_password",
        AuthKind::OAuth2 => "oauth2",
    }
}

fn account_from_row(row: &Row<'_>) -> rusqlite::Result<Account> {
    Ok(Account {
        id: row.get(0)?,
        email: row.get(1)?,
        display_name: row.get(2)?,
        provider: {
            let raw: String = row.get(3)?;
            ProviderKind::parse(&raw)
        },
        color: row.get(4)?,
        imap: ServerConfig {
            host: row.get(5)?,
            port: row.get::<_, u16>(6)?,
            security: security_from_str(&row.get::<_, String>(7)?),
        },
        smtp: ServerConfig {
            host: row.get(8)?,
            port: row.get::<_, u16>(9)?,
            security: security_from_str(&row.get::<_, String>(10)?),
        },
        username: row.get(11)?,
        smtp_username: row.get(12)?,
        auth_kind: auth_from_str(&row.get::<_, String>(13)?),
        created_at: parse_dt(&row.get::<_, String>(14)?).unwrap_or_else(Utc::now),
    })
}

const ACCOUNT_COLUMNS: &str = "id, email, display_name, provider, color, imap_host, imap_port, imap_security, \
    smtp_host, smtp_port, smtp_security, username, smtp_username, auth_kind, created_at";

impl Store {
    pub fn upsert_account(&self, account: &Account) -> StoreResult<()> {
        self.conn.execute(
            "INSERT INTO accounts (id, email, display_name, provider, color, imap_host, imap_port, imap_security,
                smtp_host, smtp_port, smtp_security, username, smtp_username, auth_kind, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
             ON CONFLICT(id) DO UPDATE SET
                email=excluded.email, display_name=excluded.display_name, provider=excluded.provider,
                color=excluded.color, imap_host=excluded.imap_host, imap_port=excluded.imap_port,
                imap_security=excluded.imap_security, smtp_host=excluded.smtp_host, smtp_port=excluded.smtp_port,
                smtp_security=excluded.smtp_security, username=excluded.username,
                smtp_username=excluded.smtp_username, auth_kind=excluded.auth_kind",
            params![
                account.id,
                account.email,
                account.display_name,
                account.provider.as_str(),
                account.color,
                account.imap.host,
                account.imap.port,
                security_as_str(account.imap.security),
                account.smtp.host,
                account.smtp.port,
                security_as_str(account.smtp.security),
                account.username,
                account.smtp_username,
                auth_as_str(account.auth_kind),
                account.created_at.to_rfc3339(),
            ],
        )?;
        Ok(())
    }

    pub fn get_account(&self, id: &str) -> StoreResult<Option<Account>> {
        let sql = format!("SELECT {ACCOUNT_COLUMNS} FROM accounts WHERE id = ?1");
        Ok(self
            .conn
            .query_row(&sql, params![id], account_from_row)
            .optional()?)
    }

    pub fn list_accounts(&self) -> StoreResult<Vec<Account>> {
        let sql = format!("SELECT {ACCOUNT_COLUMNS} FROM accounts ORDER BY created_at ASC, id ASC");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], account_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Removes an account and everything cached for it, including FTS rows.
    pub fn remove_account(&self, id: &str) -> StoreResult<bool> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM message_fts WHERE rowid IN (SELECT id FROM messages WHERE account_id = ?1)",
            params![id],
        )?;
        let changed = tx.execute("DELETE FROM accounts WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(changed > 0)
    }

    /// Sidebar data: each account with inbox unread/total counts and last sync time.
    pub fn list_account_overviews(&self) -> StoreResult<Vec<AccountOverview>> {
        let accounts = self.list_accounts()?;
        let mut out = Vec::with_capacity(accounts.len());
        for account in accounts {
            let (unread, total): (i64, i64) = self.conn.query_row(
                "SELECT COALESCE(SUM(fm.seen = 0), 0), COUNT(*)
                 FROM folder_messages fm JOIN mailboxes mb ON mb.id = fm.mailbox_id
                 WHERE fm.account_id = ?1 AND fm.deleted = 0 AND mb.role = 'inbox'",
                params![account.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let last_synced: Option<String> = self.conn.query_row(
                "SELECT MAX(last_synced_at) FROM mailboxes WHERE account_id = ?1",
                params![account.id],
                |r| r.get(0),
            )?;
            out.push(AccountOverview {
                account,
                unread: unread.max(0) as u32,
                total: total.max(0) as u32,
                last_synced_at: last_synced.as_deref().and_then(parse_dt),
            });
        }
        Ok(out)
    }

    /// Inserts or updates a mailbox; preserves existing sync state and counters.
    pub fn upsert_mailbox(
        &self,
        account_id: &str,
        name: &str,
        role: FolderRole,
    ) -> StoreResult<Mailbox> {
        let id = mailbox_id(account_id, name);
        self.conn.execute(
            "INSERT INTO mailboxes (id, account_id, name, role) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET role = excluded.role",
            params![id, account_id, name, role.as_str()],
        )?;
        self.get_mailbox(&id)?.ok_or_else(|| {
            crate::StoreError::Invalid(format!("mailbox {id} vanished after upsert"))
        })
    }

    pub fn get_mailbox(&self, id: &str) -> StoreResult<Option<Mailbox>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, account_id, name, role, unread_count, total_count, uidvalidity, uidnext, highest_modseq, last_synced_at
                 FROM mailboxes WHERE id = ?1",
                params![id],
                mailbox_from_row,
            )
            .optional()?)
    }

    pub fn list_mailboxes(&self, account_id: &str) -> StoreResult<Vec<Mailbox>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account_id, name, role, unread_count, total_count, uidvalidity, uidnext, highest_modseq, last_synced_at
             FROM mailboxes WHERE account_id = ?1 ORDER BY CASE role WHEN 'inbox' THEN 0 WHEN 'sent' THEN 1 WHEN 'drafts' THEN 2 WHEN 'archive' THEN 3 WHEN 'junk' THEN 4 WHEN 'trash' THEN 5 ELSE 6 END, name",
        )?;
        let rows = stmt.query_map(params![account_id], mailbox_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn find_mailbox_by_role(
        &self,
        account_id: &str,
        role: FolderRole,
    ) -> StoreResult<Option<Mailbox>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, account_id, name, role, unread_count, total_count, uidvalidity, uidnext, highest_modseq, last_synced_at
                 FROM mailboxes WHERE account_id = ?1 AND role = ?2 ORDER BY name LIMIT 1",
                params![account_id, role.as_str()],
                mailbox_from_row,
            )
            .optional()?)
    }

    pub fn update_mailbox_sync_state(
        &self,
        mailbox_id: &str,
        uidvalidity: Option<u32>,
        uidnext: Option<u32>,
        highest_modseq: Option<u64>,
        last_synced_at: DateTime<Utc>,
    ) -> StoreResult<()> {
        self.conn.execute(
            "UPDATE mailboxes SET uidvalidity = ?2, uidnext = ?3, highest_modseq = ?4, last_synced_at = ?5 WHERE id = ?1",
            params![mailbox_id, uidvalidity, uidnext, highest_modseq.map(|v| v as i64), last_synced_at.to_rfc3339()],
        )?;
        self.refresh_mailbox_counts(mailbox_id)?;
        Ok(())
    }

    /// Recomputes unread/total counters stored on the mailbox row.
    pub fn refresh_mailbox_counts(&self, mailbox_id: &str) -> StoreResult<()> {
        self.conn.execute(
            "UPDATE mailboxes SET
                total_count = (SELECT COUNT(*) FROM folder_messages WHERE mailbox_id = ?1 AND deleted = 0),
                unread_count = (SELECT COUNT(*) FROM folder_messages WHERE mailbox_id = ?1 AND deleted = 0 AND seen = 0)
             WHERE id = ?1",
            params![mailbox_id],
        )?;
        Ok(())
    }

    /// Drops all cached messages for a mailbox (used when UIDVALIDITY changes or on reset).
    pub fn reset_mailbox(&self, mailbox_id: &str) -> StoreResult<()> {
        let account_id: Option<String> = self
            .conn
            .query_row(
                "SELECT account_id FROM mailboxes WHERE id = ?1",
                params![mailbox_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(account_id) = account_id else {
            return Ok(());
        };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM folder_messages WHERE mailbox_id = ?1",
            params![mailbox_id],
        )?;
        tx.execute(
            "DELETE FROM pending_ops WHERE mailbox_id = ?1 AND account_id = ?2",
            params![mailbox_id, account_id],
        )?;
        tx.execute(
            "UPDATE mailboxes SET uidvalidity = NULL, uidnext = NULL, highest_modseq = NULL, last_synced_at = NULL,
                unread_count = 0, total_count = 0 WHERE id = ?1",
            params![mailbox_id],
        )?;
        cleanup_orphans(&tx, &account_id)?;
        tx.commit()?;
        Ok(())
    }

    /// Removes placements for messages that disappeared from the server.
    /// `keep_uids` is the full UID list currently on the server for this mailbox/uidvalidity.
    pub fn prune_mailbox(
        &self,
        mailbox_id: &str,
        uidvalidity: u32,
        keep_uids: &[u32],
    ) -> StoreResult<usize> {
        let account_id: Option<String> = self
            .conn
            .query_row(
                "SELECT account_id FROM mailboxes WHERE id = ?1",
                params![mailbox_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(account_id) = account_id else {
            return Ok(0);
        };
        let tx = self.conn.unchecked_transaction()?;
        let mut removed = tx.execute(
            "DELETE FROM folder_messages WHERE mailbox_id = ?1 AND uidvalidity != ?2",
            params![mailbox_id, uidvalidity],
        )?;
        if keep_uids.is_empty() {
            removed += tx.execute(
                "DELETE FROM folder_messages WHERE mailbox_id = ?1 AND uidvalidity = ?2",
                params![mailbox_id, uidvalidity],
            )?;
        } else {
            tx.execute_batch("CREATE TEMP TABLE IF NOT EXISTS keep_uids (uid INTEGER PRIMARY KEY); DELETE FROM keep_uids;")?;
            {
                let mut ins = tx.prepare("INSERT OR IGNORE INTO keep_uids (uid) VALUES (?1)")?;
                for uid in keep_uids {
                    ins.execute(params![uid])?;
                }
            }
            removed += tx.execute(
                "DELETE FROM folder_messages WHERE mailbox_id = ?1 AND uidvalidity = ?2
                   AND uid NOT IN (SELECT uid FROM keep_uids)",
                params![mailbox_id, uidvalidity],
            )?;
            tx.execute("DELETE FROM keep_uids", [])?;
        }
        cleanup_orphans(&tx, &account_id)?;
        tx.commit()?;
        self.refresh_mailbox_counts(mailbox_id)?;
        Ok(removed)
    }
}

fn mailbox_from_row(row: &Row<'_>) -> rusqlite::Result<Mailbox> {
    Ok(Mailbox {
        id: row.get(0)?,
        account_id: row.get(1)?,
        name: row.get(2)?,
        role: FolderRole::parse(&row.get::<_, String>(3)?),
        unread_count: row.get::<_, i64>(4)?.max(0) as u32,
        total_count: row.get::<_, i64>(5)?.max(0) as u32,
        uidvalidity: row.get(6)?,
        uidnext: row.get(7)?,
        highest_modseq: row.get::<_, Option<i64>>(8)?.map(|v| v.max(0) as u64),
        last_synced_at: row
            .get::<_, Option<String>>(9)?
            .as_deref()
            .and_then(parse_dt),
    })
}

/// Deletes messages with no remaining placements, their FTS rows and attachments.
pub(crate) fn cleanup_orphans(conn: &rusqlite::Connection, account_id: &str) -> StoreResult<usize> {
    conn.execute(
        "DELETE FROM message_fts WHERE rowid IN (
            SELECT m.id FROM messages m WHERE m.account_id = ?1
              AND NOT EXISTS (SELECT 1 FROM folder_messages fm WHERE fm.message_id = m.id)
        )",
        params![account_id],
    )?;
    let removed = conn.execute(
        "DELETE FROM messages WHERE account_id = ?1
           AND NOT EXISTS (SELECT 1 FROM folder_messages fm WHERE fm.message_id = messages.id)",
        params![account_id],
    )?;
    Ok(removed)
}
