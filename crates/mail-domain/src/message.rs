//! Message-related domain types shared by the store, protocols and engine.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::account::{AccountId, FolderRole, MailboxId, ProviderKind};

pub type MessageId = i64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    pub name: Option<String>,
    pub email: String,
}

impl Address {
    pub fn new(name: Option<impl Into<String>>, email: impl Into<String>) -> Self {
        Self {
            name: name
                .map(Into::into)
                .filter(|s: &String| !s.trim().is_empty()),
            email: email.into(),
        }
    }

    pub fn display_name(&self) -> &str {
        self.name
            .as_deref()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(&self.email)
    }
}

/// Message flags tracked per folder placement (IMAP flags are per UID).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageFlags {
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    pub draft: bool,
    pub deleted: bool,
    pub forwarded: bool,
}

/// Flags reported by an IMAP server, kept as raw lowercase names minus the backslash.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawFlags(pub Vec<String>);

impl RawFlags {
    pub fn has(&self, flag: &str) -> bool {
        self.0.iter().any(|f| f.eq_ignore_ascii_case(flag))
    }

    pub fn to_parsed(&self) -> MessageFlags {
        MessageFlags {
            seen: self.has("seen"),
            flagged: self.has("flagged"),
            answered: self.has("answered"),
            draft: self.has("draft"),
            deleted: self.has("deleted"),
            forwarded: self.has("forwarded") || self.has("$forwarded"),
        }
    }

    pub fn from_parsed(flags: MessageFlags) -> Vec<&'static str> {
        let mut out = Vec::new();
        if flags.seen {
            out.push("seen");
        }
        if flags.flagged {
            out.push("flagged");
        }
        if flags.answered {
            out.push("answered");
        }
        if flags.draft {
            out.push("draft");
        }
        if flags.deleted {
            out.push("deleted");
        }
        if flags.forwarded {
            out.push("$forwarded");
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedAttachment {
    pub filename: String,
    pub mime: String,
    pub size_bytes: u64,
    pub content_id: Option<String>,
    pub is_inline: bool,
    pub data: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AttachmentMeta {
    pub id: i64,
    pub filename: String,
    pub mime: String,
    pub size_bytes: u64,
    pub content_id: Option<String>,
    pub is_inline: bool,
}

/// Result of parsing an RFC 5322 / MIME message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ParsedMessage {
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub subject: String,
    pub from: Option<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub reply_to: Option<Address>,
    pub date: Option<DateTime<Utc>>,
    pub body_text: Option<String>,
    pub body_html: Option<String>,
    pub snippet: String,
    pub has_attachments: bool,
    pub attachments: Vec<ParsedAttachment>,
    pub raw_size: u64,
    /// SHA-256 of the raw RFC 5322 bytes; used to deduplicate messages without Message-ID.
    pub raw_sha256: String,
}

/// One row in the unified inbox or in a folder view, after thread collapsing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageSummary {
    pub id: MessageId,
    pub thread_id: Option<String>,
    pub account_id: AccountId,
    pub account_email: String,
    pub account_name: String,
    pub account_color: String,
    pub provider: ProviderKind,
    pub mailbox_id: MailboxId,
    pub mailbox_name: String,
    pub mailbox_role: FolderRole,
    pub uid: u32,
    pub uidvalidity: u32,
    pub subject: String,
    pub from: Address,
    pub to: Vec<Address>,
    pub snippet: String,
    pub date: DateTime<Utc>,
    pub flags: MessageFlags,
    pub has_attachments: bool,
    pub attachment_count: u32,
    pub size_bytes: u32,
    pub has_body: bool,
    /// Number of messages in the conversation matching the current filter (1 if not grouped).
    pub thread_count: u32,
    /// Number of unread messages in the conversation matching the current filter.
    pub thread_unread: u32,
}

/// Full message for the reading pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageDetail {
    pub summary: MessageSummary,
    pub message_id_header: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub reply_to: Option<Address>,
    pub body_text: String,
    pub body_html: Option<String>,
    pub attachments: Vec<AttachmentMeta>,
    pub has_body: bool,
}

/// A parsed message ready to be stored in a folder placement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncomingMessage {
    pub parsed: ParsedMessage,
    pub uid: u32,
    pub uidvalidity: u32,
    pub flags: MessageFlags,
    pub size_bytes: u32,
    pub internal_date: Option<DateTime<Utc>>,
    pub modseq: Option<u64>,
    /// Full RFC 5322 bytes are present only when the body was downloaded.
    pub has_body: bool,
}

/// Message to be sent via SMTP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingAttachment {
    pub filename: String,
    pub mime: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SendDraft {
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub subject: String,
    pub body_text: String,
    pub body_html: Option<String>,
    pub attachments: Vec<OutgoingAttachment>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendReceipt {
    pub message_id_header: String,
    pub accepted: Vec<String>,
    pub queued: bool,
}
