//! Unified inbox queries over the local cache.

use chrono::DateTime;
use rusqlite::types::Value;
use rusqlite::{Row, params_from_iter};
use wbs_mail_domain::{
    Address, FolderRole, InboxPage, MessageFlags, MessageSummary, PageCursor, ProviderKind,
    UnifiedQuery,
};

use crate::{Store, StoreResult};

/// Turns free-form user input into a safe FTS5 MATCH expression (prefix search, AND semantics).
pub fn build_fts_query(input: &str) -> Option<String> {
    let terms: Vec<String> = input
        .split_whitespace()
        .filter(|t| t.chars().any(|c| c.is_alphanumeric()))
        .map(|t| format!("\"{}\"*", t.replace('"', "\"\"")))
        .collect();
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" AND "))
    }
}

const FILTERED_COLUMNS: &str = "
    m.id AS id, m.thread_id AS thread_id, m.date_epoch AS date_epoch, m.subject AS subject,
    m.snippet AS snippet, m.from_name AS from_name, m.from_email AS from_email, m.to_json AS to_json,
    m.has_attachments AS has_attachments, m.attachment_count AS attachment_count, m.has_body AS has_body,
    m.size_bytes AS msg_size, fm.mailbox_id AS mailbox_id, fm.uid AS uid, fm.uidvalidity AS uidvalidity,
    fm.seen AS seen, fm.flagged AS flagged, fm.answered AS answered, fm.draft AS draft, fm.deleted AS deleted,
    fm.forwarded AS forwarded, mb.name AS mailbox_name, mb.role AS mailbox_role, m.account_id AS account_id,
    a.email AS account_email, a.display_name AS account_name, a.color AS account_color, a.provider AS provider,
    COALESCE(NULLIF(m.thread_id, ''), 'm:' || m.id) AS thread_key";

const SUMMARY_COLUMNS: &str = "
    id, thread_id, date_epoch, subject, snippet, from_name, from_email, to_json, has_attachments,
    attachment_count, has_body, msg_size, mailbox_id, uid, uidvalidity, seen, flagged, answered, draft,
    deleted, forwarded, mailbox_name, mailbox_role, account_id, account_email, account_name, account_color,
    provider, thread_count, thread_unread";

impl Store {
    /// Lists the unified inbox / a folder with optional filters, search and cursor pagination.
    pub fn list_messages(&self, query: &UnifiedQuery) -> StoreResult<InboxPage> {
        let limit = query.limit.clamp(1, 200) as i64;
        let fts = query.search.as_deref().and_then(build_fts_query);

        let mut from = String::from(
            "FROM folder_messages fm
             JOIN mailboxes mb ON mb.id = fm.mailbox_id
             JOIN messages m ON m.id = fm.message_id
             JOIN accounts a ON a.id = m.account_id",
        );
        let mut joins = String::new();
        let mut where_clauses: Vec<String> = vec!["fm.deleted = 0".to_string()];
        let mut args: Vec<Value> = Vec::new();

        if fts.is_some() {
            from.push_str(" JOIN message_fts fts ON fts.rowid = m.id");
        }

        if let Some(mailbox_id) = query.mailbox_id.as_deref() {
            where_clauses.push("fm.mailbox_id = ?".into());
            args.push(Value::Text(mailbox_id.to_string()));
        } else if query.role == FolderRole::Flagged {
            where_clauses.push("fm.flagged = 1".into());
            where_clauses.push("mb.role NOT IN ('all', 'flagged')".into());
        } else {
            where_clauses.push("mb.role = ?".into());
            args.push(Value::Text(query.role.as_str().to_string()));
        }

        if !query.account_ids.is_empty() {
            let placeholders = vec!["?"; query.account_ids.len()].join(", ");
            where_clauses.push(format!("m.account_id IN ({placeholders})"));
            for id in &query.account_ids {
                args.push(Value::Text(id.clone()));
            }
        }
        if query.unread_only {
            where_clauses.push("fm.seen = 0".into());
        }
        if query.flagged_only {
            where_clauses.push("fm.flagged = 1".into());
        }
        if query.has_attachments_only {
            where_clauses.push("m.has_attachments = 1".into());
        }
        if let Some(ref fts) = fts {
            where_clauses.push("fts.message_fts MATCH ?".into());
            args.push(Value::Text(fts.clone()));
        }
        if !joins.is_empty() {
            from.push_str(&joins);
            joins.clear();
        }

        let filtered_cte = format!(
            "WITH filtered AS (SELECT {FILTERED_COLUMNS} {from} WHERE {})",
            where_clauses.join(" AND ")
        );

        let total_sql = if query.collapse_threads {
            format!("{filtered_cte} SELECT COUNT(DISTINCT thread_key) FROM filtered")
        } else {
            format!("{filtered_cte} SELECT COUNT(*) FROM filtered")
        };
        let total: i64 = self
            .conn
            .query_row(&total_sql, params_from_iter(args.iter()), |r| r.get(0))?;

        let cursor = query.cursor.as_deref().and_then(PageCursor::decode);
        let mut page_args = args.clone();
        let mut page_where = String::new();
        if let Some(c) = cursor {
            page_where = "WHERE date_epoch < ? OR (date_epoch = ? AND id < ?)".to_string();
            page_args.push(Value::Integer(c.date_epoch));
            page_args.push(Value::Integer(c.date_epoch));
            page_args.push(Value::Integer(c.id));
        }
        page_args.push(Value::Integer(limit + 1));

        let page_sql = if query.collapse_threads {
            format!(
                "{filtered_cte},
                 agg AS (
                    SELECT thread_key, COUNT(DISTINCT id) AS thread_count,
                           COUNT(DISTINCT CASE WHEN seen = 0 THEN id END) AS thread_unread
                    FROM filtered GROUP BY thread_key
                 ),
                 ranked AS (
                    SELECT filtered.*, agg.thread_count AS thread_count, agg.thread_unread AS thread_unread,
                           ROW_NUMBER() OVER (PARTITION BY filtered.thread_key ORDER BY filtered.date_epoch DESC, filtered.id DESC) AS rn
                    FROM filtered JOIN agg ON agg.thread_key = filtered.thread_key
                 )
                 SELECT {SUMMARY_COLUMNS} FROM ranked
                 {page_where_ranked}
                 ORDER BY date_epoch DESC, id DESC
                 LIMIT ?",
                page_where_ranked = if page_where.is_empty() {
                    "WHERE rn = 1".to_string()
                } else {
                    format!("{} AND rn = 1", page_where.replace("WHERE ", "WHERE (") + ")")
                },
            )
        } else {
            format!(
                "{filtered_cte}
                 SELECT id, thread_id, date_epoch, subject, snippet, from_name, from_email, to_json,
                        has_attachments, attachment_count, has_body, msg_size, mailbox_id, uid, uidvalidity,
                        seen, flagged, answered, draft, deleted, forwarded, mailbox_name, mailbox_role,
                        account_id, account_email, account_name, account_color, provider,
                        1 AS thread_count, CASE WHEN seen = 0 THEN 1 ELSE 0 END AS thread_unread
                 FROM filtered
                 {page_where}
                 ORDER BY date_epoch DESC, id DESC
                 LIMIT ?"
            )
        };

        let mut stmt = self.conn.prepare(&page_sql)?;
        let mut items: Vec<MessageSummary> = stmt
            .query_map(params_from_iter(page_args.iter()), summary_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let has_more = items.len() as i64 > limit;
        if has_more {
            items.pop();
        }
        let next_cursor = if has_more {
            items.last().map(|m| {
                PageCursor {
                    date_epoch: m.date.timestamp(),
                    id: m.id,
                }
                .encode()
            })
        } else {
            None
        };

        Ok(InboxPage {
            items,
            next_cursor,
            total: total.max(0) as u32,
        })
    }

    /// Returns up to `limit` newest message ids for an account (used for body prefetch decisions).
    pub fn message_has_body(&self, message_id: i64) -> StoreResult<Option<bool>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conn
            .query_row(
                "SELECT has_body FROM messages WHERE id = ?1",
                [message_id],
                |r| r.get::<_, i64>(0).map(|v| v != 0),
            )
            .optional()?)
    }
}

fn parse_provider(value: &str) -> ProviderKind {
    ProviderKind::parse(value)
}

fn summary_from_row(row: &Row<'_>) -> rusqlite::Result<MessageSummary> {
    let from_name: Option<String> = row.get(5)?;
    let from_email: String = row.get(6)?;
    let to_json: String = row.get(7)?;
    let to: Vec<Address> = serde_json::from_str(&to_json).unwrap_or_default();
    let date_epoch: i64 = row.get(2)?;
    let date = DateTime::from_timestamp(date_epoch, 0)
        .unwrap_or_else(|| DateTime::from_timestamp(0, 0).expect("unix epoch is valid"));
    let provider_raw: String = row.get(27)?;
    let mailbox_role_raw: String = row.get(22)?;
    Ok(MessageSummary {
        id: row.get(0)?,
        thread_id: row.get(1)?,
        date,
        subject: row.get(3)?,
        snippet: row.get(4)?,
        from: Address {
            name: from_name,
            email: from_email,
        },
        to,
        has_attachments: row.get::<_, i64>(8)? != 0,
        attachment_count: row.get::<_, i64>(9)?.max(0) as u32,
        has_body: row.get::<_, i64>(10)? != 0,
        size_bytes: row.get::<_, i64>(11)?.max(0) as u32,
        mailbox_id: row.get(12)?,
        uid: row.get(13)?,
        uidvalidity: row.get(14)?,
        flags: MessageFlags {
            seen: row.get::<_, i64>(15)? != 0,
            flagged: row.get::<_, i64>(16)? != 0,
            answered: row.get::<_, i64>(17)? != 0,
            draft: row.get::<_, i64>(18)? != 0,
            deleted: row.get::<_, i64>(19)? != 0,
            forwarded: row.get::<_, i64>(20)? != 0,
        },
        mailbox_name: row.get(21)?,
        mailbox_role: FolderRole::parse(&mailbox_role_raw),
        account_id: row.get(23)?,
        account_email: row.get(24)?,
        account_name: row.get(25)?,
        account_color: row.get(26)?,
        provider: parse_provider(&provider_raw),
        thread_count: row.get::<_, i64>(28)?.max(1) as u32,
        thread_unread: row.get::<_, i64>(29)?.max(0) as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_safe_prefix_fts_query() {
        assert_eq!(build_fts_query("  "), None);
        assert_eq!(build_fts_query("---"), None);
        assert_eq!(
            build_fts_query("отчёт \"проект\" 2026"),
            Some("\"отчёт\"* AND \"\"\"проект\"\"\"* AND \"2026\"*".into())
        );
    }
}
