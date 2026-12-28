//! Message, placement, attachment and thread persistence.

use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use wbs_mail_domain::{
    Address, AttachmentMeta, FolderRole, IncomingMessage, MessageDetail, MessageFlags,
    MessageSummary, ParsedAttachment, ParsedMessage, ProviderKind, ThreadInput, assign_threads,
    normalize_message_id,
};

use crate::accounts::cleanup_orphans;
use crate::{Store, StoreError, StoreResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpsertOutcome {
    pub message_id: i64,
    /// True when a new message row was created (false when an existing message was updated).
    pub inserted: bool,
}

/// Cached state of one message placement inside a mailbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacementState {
    pub uid: u32,
    pub message_id: i64,
    pub has_body: bool,
}

/// Raw bytes of an inline image attachment referenced from the HTML body via `cid:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineAttachment {
    pub content_id: String,
    pub filename: String,
    pub mime: String,
    pub data: Vec<u8>,
}

pub(crate) fn now_rfc3339() -> String {
    Utc::now().to_rfc3339()
}

pub(crate) fn snippet_from_text(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let prefix: String = chars.by_ref().take(180).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

fn to_emails_text(addresses: &[Address]) -> String {
    addresses
        .iter()
        .map(|a| match &a.name {
            Some(name) if !name.trim().is_empty() => format!("{name} {}", a.email),
            _ => a.email.clone(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn fts_upsert(
    conn: &Connection,
    id: i64,
    subject: &str,
    body_text: Option<&str>,
    from_name: Option<&str>,
    from_email: &str,
    to: &[Address],
) -> StoreResult<()> {
    conn.execute("DELETE FROM message_fts WHERE rowid = ?1", params![id])?;
    conn.execute(
        "INSERT INTO message_fts (rowid, subject, body_text, from_name, from_email, to_emails)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            id,
            subject,
            body_text.unwrap_or(""),
            from_name.unwrap_or(""),
            from_email,
            to_emails_text(to),
        ],
    )?;
    Ok(())
}

fn replace_attachments(
    conn: &Connection,
    message_id: i64,
    attachments: &[ParsedAttachment],
) -> StoreResult<()> {
    conn.execute(
        "DELETE FROM attachments WHERE message_id = ?1",
        params![message_id],
    )?;
    let mut stmt = conn.prepare(
        "INSERT INTO attachments (message_id, filename, mime, size_bytes, content_id, is_inline, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for a in attachments {
        let data: Option<&[u8]> = a.data.as_deref();
        stmt.execute(params![
            message_id,
            a.filename,
            a.mime,
            a.size_bytes as i64,
            a.content_id,
            i64::from(a.is_inline),
            data,
        ])?;
    }
    Ok(())
}

fn parse_addresses(json: &str) -> Vec<Address> {
    serde_json::from_str::<Vec<Address>>(json).unwrap_or_default()
}

fn normalized_opt(value: Option<&str>) -> Option<String> {
    value.and_then(normalize_message_id)
}

/// Inserts/updates a message and its placement inside a transaction.
fn upsert_message_in_mailbox(
    conn: &Connection,
    account_id: &str,
    mailbox_id: &str,
    incoming: &IncomingMessage,
) -> StoreResult<UpsertOutcome> {
    let parsed = &incoming.parsed;
    let message_id_header = normalized_opt(parsed.message_id.as_deref());
    let in_reply_to = normalized_opt(parsed.in_reply_to.as_deref());
    let references: Vec<String> = parsed
        .references
        .iter()
        .filter_map(|r| normalize_message_id(r))
        .collect();
    let references_json = serde_json::to_string(&references)?;
    let to_json = serde_json::to_string(&parsed.to)?;
    let cc_json = serde_json::to_string(&parsed.cc)?;
    let bcc_json = serde_json::to_string(&parsed.bcc)?;
    let reply_to_json = match &parsed.reply_to {
        Some(a) => Some(serde_json::to_string(a)?),
        None => None,
    };
    let from = parsed.from.clone().unwrap_or(Address {
        name: None,
        email: String::new(),
    });
    let date = parsed
        .date
        .or(incoming.internal_date)
        .unwrap_or_else(Utc::now);
    let date_epoch = date.timestamp();
    let size_bytes = if incoming.size_bytes > 0 {
        incoming.size_bytes
    } else {
        parsed.raw_size.min(u32::MAX as u64) as u32
    };
    let has_body = incoming.has_body;
    let has_attachments = parsed.has_attachments || !parsed.attachments.is_empty();
    let attachment_count = parsed.attachments.len() as u32;
    let snippet = if has_body {
        parsed.snippet.clone()
    } else {
        String::new()
    };
    let body_text = if has_body {
        parsed.body_text.as_deref()
    } else {
        None
    };
    let body_html = if has_body {
        parsed.body_html.as_deref()
    } else {
        None
    };

    let mut existing: Option<(i64, bool)> = None;
    if let Some(ref mid) = message_id_header {
        existing = conn
            .query_row(
                "SELECT id, has_body FROM messages WHERE account_id = ?1 AND message_id_header = ?2",
                params![account_id, mid],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? != 0)),
            )
            .optional()?;
    }
    if existing.is_none() {
        existing = conn
            .query_row(
                "SELECT id, has_body FROM messages WHERE account_id = ?1 AND raw_sha256 = ?2",
                params![account_id, parsed.raw_sha256],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? != 0)),
            )
            .optional()?;
    }

    let (message_id, inserted) = match existing {
        Some((id, old_has_body)) => {
            if has_body {
                conn.execute(
                    "UPDATE messages SET message_id_header = COALESCE(?2, message_id_header),
                        in_reply_to = ?3, references_json = ?4, subject = ?5, from_name = ?6, from_email = ?7,
                        to_json = ?8, cc_json = ?9, bcc_json = ?10, reply_to_json = ?11, date_epoch = ?12,
                        snippet = ?13, body_text = ?14, body_html = ?15, has_attachments = ?16,
                        attachment_count = ?17, size_bytes = ?18, has_body = 1, updated_at = ?19
                     WHERE id = ?1",
                    params![
                        id,
                        message_id_header,
                        in_reply_to,
                        references_json,
                        parsed.subject,
                        from.name,
                        from.email,
                        to_json,
                        cc_json,
                        bcc_json,
                        reply_to_json,
                        date_epoch,
                        snippet,
                        body_text,
                        body_html,
                        i64::from(has_attachments),
                        attachment_count as i64,
                        size_bytes as i64,
                        now_rfc3339(),
                    ],
                )?;
                replace_attachments(conn, id, &parsed.attachments)?;
                fts_upsert(
                    conn,
                    id,
                    &parsed.subject,
                    body_text,
                    from.name.as_deref(),
                    &from.email,
                    &parsed.to,
                )?;
            } else if !old_has_body {
                conn.execute(
                    "UPDATE messages SET message_id_header = COALESCE(?2, message_id_header),
                        in_reply_to = ?3, references_json = ?4, subject = ?5, from_name = ?6, from_email = ?7,
                        to_json = ?8, cc_json = ?9, bcc_json = ?10, reply_to_json = ?11, date_epoch = ?12,
                        size_bytes = MAX(size_bytes, ?13), updated_at = ?14
                     WHERE id = ?1",
                    params![
                        id,
                        message_id_header,
                        in_reply_to,
                        references_json,
                        parsed.subject,
                        from.name,
                        from.email,
                        to_json,
                        cc_json,
                        bcc_json,
                        reply_to_json,
                        date_epoch,
                        size_bytes as i64,
                        now_rfc3339(),
                    ],
                )?;
                fts_upsert(
                    conn,
                    id,
                    &parsed.subject,
                    None,
                    from.name.as_deref(),
                    &from.email,
                    &parsed.to,
                )?;
            }
            (id, false)
        }
        None => {
            conn.execute(
                "INSERT INTO messages (account_id, message_id_header, in_reply_to, references_json, subject,
                    from_name, from_email, to_json, cc_json, bcc_json, reply_to_json, date_epoch, snippet,
                    body_text, body_html, has_attachments, attachment_count, size_bytes, raw_sha256, has_body, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21)",
                params![
                    account_id,
                    message_id_header,
                    in_reply_to,
                    references_json,
                    parsed.subject,
                    from.name,
                    from.email,
                    to_json,
                    cc_json,
                    bcc_json,
                    reply_to_json,
                    date_epoch,
                    snippet,
                    body_text,
                    body_html,
                    i64::from(has_attachments),
                    attachment_count as i64,
                    size_bytes as i64,
                    parsed.raw_sha256,
                    i64::from(has_body),
                    now_rfc3339(),
                ],
            )?;
            let id = conn.last_insert_rowid();
            if has_body {
                replace_attachments(conn, id, &parsed.attachments)?;
            }
            fts_upsert(
                conn,
                id,
                &parsed.subject,
                body_text,
                from.name.as_deref(),
                &from.email,
                &parsed.to,
            )?;
            (id, true)
        }
    };

    let f = incoming.flags;
    conn.execute(
        "INSERT INTO folder_messages (message_id, account_id, mailbox_id, uidvalidity, uid, seen, flagged, answered,
            draft, deleted, forwarded, size_bytes, internal_date, modseq)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
         ON CONFLICT(mailbox_id, uidvalidity, uid) DO UPDATE SET
            message_id = excluded.message_id, seen = excluded.seen, flagged = excluded.flagged,
            answered = excluded.answered, draft = excluded.draft, deleted = excluded.deleted,
            forwarded = excluded.forwarded, size_bytes = excluded.size_bytes,
            internal_date = excluded.internal_date, modseq = excluded.modseq",
        params![
            message_id,
            account_id,
            mailbox_id,
            incoming.uidvalidity,
            incoming.uid,
            i64::from(f.seen),
            i64::from(f.flagged),
            i64::from(f.answered),
            i64::from(f.draft),
            i64::from(f.deleted),
            i64::from(f.forwarded),
            size_bytes as i64,
            incoming.internal_date.map(|d| d.to_rfc3339()),
            incoming.modseq.map(|v| v as i64),
        ],
    )?;
    Ok(UpsertOutcome {
        message_id,
        inserted,
    })
}

impl Store {
    /// Inserts or updates a batch of messages for one mailbox, then recomputes conversations.
    pub fn upsert_incoming_batch(
        &self,
        account_id: &str,
        mailbox_id: &str,
        incoming: &[IncomingMessage],
    ) -> StoreResult<Vec<UpsertOutcome>> {
        if incoming.is_empty() {
            return Ok(Vec::new());
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut outcomes = Vec::with_capacity(incoming.len());
        for msg in incoming {
            outcomes.push(upsert_message_in_mailbox(&tx, account_id, mailbox_id, msg)?);
        }
        recompute_threads_in(&tx, account_id)?;
        tx.commit()?;
        Ok(outcomes)
    }

    /// Recomputes thread ids for every message of the account from current headers.
    pub fn recompute_threads(&self, account_id: &str) -> StoreResult<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let changed = recompute_threads_in(&tx, account_id)?;
        tx.commit()?;
        Ok(changed)
    }

    /// Updates flags of a placement from server data (no pending op is created).
    pub fn update_flags_from_server(
        &self,
        mailbox_id: &str,
        uidvalidity: u32,
        uid: u32,
        flags: MessageFlags,
        modseq: Option<u64>,
    ) -> StoreResult<bool> {
        let changed = self.conn.execute(
            "UPDATE folder_messages SET seen=?4, flagged=?5, answered=?6, draft=?7, deleted=?8, forwarded=?9,
                modseq=COALESCE(?10, modseq)
             WHERE mailbox_id=?1 AND uidvalidity=?2 AND uid=?3",
            params![
                mailbox_id,
                uidvalidity,
                uid,
                i64::from(flags.seen),
                i64::from(flags.flagged),
                i64::from(flags.answered),
                i64::from(flags.draft),
                i64::from(flags.deleted),
                i64::from(flags.forwarded),
                modseq.map(|v| v as i64),
            ],
        )?;
        if changed > 0 {
            self.refresh_mailbox_counts(mailbox_id)?;
        }
        Ok(changed > 0)
    }

    /// Stores a downloaded body (and attachments) for a message that was known header-only.
    pub fn update_message_body(&self, message_id: i64, parsed: &ParsedMessage) -> StoreResult<()> {
        let tx = self.conn.unchecked_transaction()?;
        let from_name: Option<String> = parsed.from.as_ref().and_then(|a| a.name.clone());
        let from_email: String = parsed
            .from
            .as_ref()
            .map(|a| a.email.clone())
            .unwrap_or_default();
        let has_attachments = parsed.has_attachments || !parsed.attachments.is_empty();
        let attachment_count = parsed.attachments.len() as i64;
        let snippet = if parsed.snippet.is_empty() {
            parsed
                .body_text
                .as_deref()
                .map(snippet_from_text)
                .unwrap_or_default()
        } else {
            parsed.snippet.clone()
        };
        let updated = tx.execute(
            "UPDATE messages SET snippet = ?2, body_text = ?3, body_html = ?4, has_attachments = ?5,
                attachment_count = ?6, has_body = 1, updated_at = ?7 WHERE id = ?1",
            params![
                message_id,
                snippet,
                parsed.body_text,
                parsed.body_html,
                i64::from(has_attachments),
                attachment_count,
                now_rfc3339(),
            ],
        )?;
        if updated == 0 {
            return Err(StoreError::Invalid(format!(
                "message {message_id} not found"
            )));
        }
        replace_attachments(&tx, message_id, &parsed.attachments)?;
        // Keep stored subject/from as parsed from headers, but index the fresh body.
        let (subject, to_json): (String, String) = tx.query_row(
            "SELECT subject, to_json FROM messages WHERE id = ?1",
            params![message_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let to = parse_addresses(&to_json);
        fts_upsert(
            &tx,
            message_id,
            &subject,
            parsed.body_text.as_deref(),
            from_name.as_deref(),
            &from_email,
            &to,
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Lists cached placements of a mailbox with their UIDs and body availability.
    /// Used by the sync engine to compute which server UIDs are new.
    pub fn list_placement_states(&self, mailbox_id: &str) -> StoreResult<Vec<PlacementState>> {
        let mut stmt = self.conn.prepare(
            "SELECT fm.uid, fm.message_id, COALESCE(m.has_body, 0)
             FROM folder_messages fm JOIN messages m ON m.id = fm.message_id
             WHERE fm.mailbox_id = ?1 ORDER BY fm.uid ASC",
        )?;
        let rows = stmt.query_map(params![mailbox_id], |r| {
            Ok(PlacementState {
                uid: r.get(0)?,
                message_id: r.get(1)?,
                has_body: r.get::<_, i64>(2)? != 0,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Loads a full message for the reading pane. If body was not downloaded yet,
    /// `has_body` is false and `body_text` is empty.
    pub fn get_message_detail(
        &self,
        message_id: i64,
        preferred_mailbox_id: Option<&str>,
    ) -> StoreResult<Option<MessageDetail>> {
        #[allow(clippy::type_complexity)]
        let row: Option<(
            String, Option<String>, Option<String>, String, Option<String>, String, Option<String>,
            String, String, String, String, Option<String>, i64, String, Option<String>, Option<String>,
            bool, u32, u32, bool, Option<String>,
        )> = self
            .conn
            .query_row(
                "SELECT account_id, message_id_header, in_reply_to, references_json, thread_id, subject,
                    from_name, from_email, to_json, cc_json, bcc_json, reply_to_json, date_epoch, snippet,
                    body_text, body_html, has_attachments, attachment_count, size_bytes, has_body,
                    (SELECT thread_id FROM messages m2 WHERE m2.id = messages.id)
                 FROM messages WHERE id = ?1",
                params![message_id],
                |r| {
                    Ok((
                        r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?,
                        r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get::<_, i64>(12)?, r.get(13)?,
                        r.get(14)?, r.get(15)?, r.get::<_, i64>(16)? != 0, r.get::<_, i64>(17)?.max(0) as u32,
                        r.get::<_, i64>(18)?.max(0) as u32, r.get::<_, i64>(19)? != 0, r.get(20)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            account_id,
            message_id_header,
            in_reply_to,
            references_json,
            thread_id,
            subject,
            from_name,
            from_email,
            to_json,
            cc_json,
            bcc_json,
            reply_to_json,
            date_epoch,
            snippet,
            body_text,
            body_html,
            has_attachments,
            attachment_count,
            size_bytes,
            has_body,
            _thread_again,
        )) = row
        else {
            return Ok(None);
        };

        let preferred = preferred_mailbox_id.unwrap_or("");
        let placement: Option<(String, u32, u32, bool, bool, bool, bool, bool, bool, String, String)> = self
            .conn
            .query_row(
                "SELECT fm.mailbox_id, fm.uid, fm.uidvalidity, fm.seen, fm.flagged, fm.answered, fm.draft,
                    fm.deleted, fm.forwarded, mb.name, mb.role
                 FROM folder_messages fm JOIN mailboxes mb ON mb.id = fm.mailbox_id
                 WHERE fm.message_id = ?1
                 ORDER BY CASE WHEN fm.mailbox_id = ?2 THEN 0 WHEN mb.role = 'inbox' THEN 1 ELSE 2 END,
                          mb.role, fm.mailbox_id
                 LIMIT 1",
                params![message_id, preferred],
                |r| {
                    Ok((
                        r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0, r.get::<_, i64>(4)? != 0,
                        r.get::<_, i64>(5)? != 0, r.get::<_, i64>(6)? != 0, r.get::<_, i64>(7)? != 0,
                        r.get::<_, i64>(8)? != 0, r.get(9)?, r.get(10)?,
                    ))
                },
            )
            .optional()?;
        let Some((
            mailbox_id,
            uid,
            uidvalidity,
            seen,
            flagged,
            answered,
            draft,
            deleted,
            forwarded,
            mailbox_name,
            mailbox_role,
        )) = placement
        else {
            return Ok(None);
        };

        let (account_email, account_name, account_color, provider, preferred_color): (
            String,
            String,
            String,
            String,
            Option<String>,
        ) = self
            .conn
            .query_row(
                "SELECT email, display_name, color, provider,
                (SELECT a2.color FROM accounts a2 WHERE a2.id = accounts.id)
             FROM accounts WHERE id = ?1",
                params![account_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?
            .unwrap_or_else(|| {
                (
                    String::new(),
                    String::new(),
                    String::new(),
                    "custom".into(),
                    None,
                )
            });

        let to = parse_addresses(&to_json);
        let cc = parse_addresses(&cc_json);
        let bcc = parse_addresses(&bcc_json);
        let reply_to = reply_to_json
            .as_deref()
            .and_then(|j| serde_json::from_str::<Address>(j).ok());
        let references: Vec<String> = serde_json::from_str(&references_json).unwrap_or_default();

        // Thread counters across the account (grouped view only; detail shows whole thread).
        let (thread_count, thread_unread): (i64, i64) = if let Some(ref tid) = thread_id {
            self.conn.query_row(
                "SELECT
                    (SELECT COUNT(*) FROM messages m2 WHERE m2.account_id = ?1 AND m2.thread_id = ?2),
                    (SELECT COUNT(*) FROM folder_messages fm2 JOIN mailboxes mb2 ON mb2.id = fm2.mailbox_id
                     JOIN messages m3 ON m3.id = fm2.message_id
                     WHERE m3.account_id = ?1 AND m3.thread_id = ?2 AND mb2.role = 'inbox'
                       AND fm2.deleted = 0 AND fm2.seen = 0)",
                params![account_id, tid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
        } else {
            (1, i64::from(!seen))
        };

        let date = DateTime::from_timestamp(date_epoch, 0)
            .unwrap_or_else(|| DateTime::from_timestamp(0, 0).expect("epoch"));
        let summary = MessageSummary {
            id: message_id,
            thread_id: thread_id.clone(),
            account_id,
            account_email,
            account_name,
            account_color: preferred_color.unwrap_or(account_color),
            provider: ProviderKind::parse(&provider),
            mailbox_id,
            mailbox_name,
            mailbox_role: FolderRole::parse(&mailbox_role),
            uid,
            uidvalidity,
            subject,
            from: Address {
                name: from_name,
                email: from_email,
            },
            to,
            snippet,
            date,
            flags: MessageFlags {
                seen,
                flagged,
                answered,
                draft,
                deleted,
                forwarded,
            },
            has_attachments,
            attachment_count,
            size_bytes,
            has_body,
            thread_count: thread_count.max(1) as u32,
            thread_unread: thread_unread.max(0) as u32,
        };

        let attachments: Vec<AttachmentMeta> = {
            let mut stmt = self.conn.prepare(
                "SELECT id, filename, mime, size_bytes, content_id, is_inline FROM attachments
                 WHERE message_id = ?1 ORDER BY id",
            )?;
            let rows = stmt.query_map(params![message_id], |r| {
                Ok(AttachmentMeta {
                    id: r.get(0)?,
                    filename: r.get(1)?,
                    mime: r.get(2)?,
                    size_bytes: r.get::<_, i64>(3)?.max(0) as u64,
                    content_id: r.get(4)?,
                    is_inline: r.get::<_, i64>(5)? != 0,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        Ok(Some(MessageDetail {
            summary,
            message_id_header,
            in_reply_to,
            references,
            cc,
            bcc,
            reply_to,
            body_text: body_text.unwrap_or_default(),
            body_html,
            attachments,
            has_body,
        }))
    }

    /// Loads attachment bytes (used when the user explicitly saves an attachment).
    pub fn get_attachment_data(
        &self,
        attachment_id: i64,
    ) -> StoreResult<Option<(String, String, Vec<u8>)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT filename, mime, data FROM attachments WHERE id = ?1",
                params![attachment_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<Vec<u8>>>(2)?.unwrap_or_default(),
                    ))
                },
            )
            .optional()?)
    }

    /// Loads image attachments that carry a Content-ID (inline pictures referenced as `cid:` from
    /// the HTML body). Some senders mark such parts as regular attachments, so `is_inline` is not
    /// required; only non-empty `content_id` + image MIME + stored bytes are returned.
    pub fn list_inline_attachments(&self, message_id: i64) -> StoreResult<Vec<InlineAttachment>> {
        let mut stmt = self.conn.prepare(
            "SELECT content_id, filename, mime, data FROM attachments
             WHERE message_id = ?1
               AND content_id IS NOT NULL AND TRIM(content_id) <> ''
               AND data IS NOT NULL AND lower(mime) LIKE 'image/%'
             ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![message_id], |r| {
            Ok(InlineAttachment {
                content_id: r.get::<_, String>(0)?,
                filename: r.get::<_, String>(1)?,
                mime: r.get::<_, String>(2)?,
                data: r.get::<_, Vec<u8>>(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Removes all cached messages and sync state for a mailbox's account (debug / account reset).
    pub fn cleanup_orphans_for_account(&self, account_id: &str) -> StoreResult<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let removed = cleanup_orphans(&tx, account_id)?;
        tx.commit()?;
        Ok(removed)
    }
}

fn recompute_threads_in(conn: &Connection, account_id: &str) -> StoreResult<usize> {
    let mut stmt = conn.prepare(
        "SELECT id, message_id_header, in_reply_to, references_json, subject, date_epoch, raw_sha256
         FROM messages WHERE account_id = ?1 ORDER BY id ASC",
    )?;
    let rows: Vec<(
        i64,
        Option<String>,
        Option<String>,
        String,
        String,
        i64,
        String,
    )> = stmt
        .query_map(params![account_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get::<_, i64>(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let inputs: Vec<ThreadInput> = rows
        .iter()
        .map(
            |(_, mid, irt, refs_json, subject, date_epoch, raw_sha)| ThreadInput {
                account_id: account_id.to_string(),
                message_id: mid.clone(),
                in_reply_to: irt.clone(),
                references: serde_json::from_str::<Vec<String>>(refs_json).unwrap_or_default(),
                subject: subject.clone(),
                date_epoch: *date_epoch,
                fallback_key: raw_sha.clone(),
            },
        )
        .collect();
    if inputs.is_empty() {
        return Ok(0);
    }
    let assigned = assign_threads(&inputs);
    let old: Vec<(i64, Option<String>)> = rows.iter().map(|(id, ..)| (*id, None)).collect();
    let _ = old;
    let mut changed = 0usize;
    let mut current: std::collections::HashMap<i64, Option<String>> =
        std::collections::HashMap::new();
    {
        let mut s = conn.prepare("SELECT id, thread_id FROM messages WHERE account_id = ?1")?;
        let it = s.query_map(params![account_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?))
        })?;
        for row in it {
            let (id, tid) = row?;
            current.insert(id, tid);
        }
    }
    let mut update = conn.prepare("UPDATE messages SET thread_id = ?2 WHERE id = ?1")?;
    for ((id, ..), thread_id) in rows.iter().zip(assigned.iter()) {
        if current.get(id).and_then(|v| v.as_deref()) != Some(thread_id.as_str()) {
            update.execute(params![id, thread_id])?;
            changed += 1;
        }
    }
    Ok(changed)
}
