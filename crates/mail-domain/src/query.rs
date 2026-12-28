//! Unified inbox queries and pages.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::account::{AccountId, FolderRole};
use crate::message::MessageSummary;

/// Filter for the unified inbox or a single folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnifiedQuery {
    /// Folder role to list. `Inbox` across all selected accounts is the unified inbox.
    pub role: FolderRole,
    /// Empty means all accounts.
    pub account_ids: Vec<AccountId>,
    /// Optional restriction to one concrete mailbox (useful for folder navigation inside an account).
    pub mailbox_id: Option<String>,
    pub unread_only: bool,
    pub flagged_only: bool,
    pub has_attachments_only: bool,
    /// Free-text search over subject, body, sender and recipients (FTS5).
    pub search: Option<String>,
    /// Collapse messages into conversations. Defaults to true.
    pub collapse_threads: bool,
    /// Maximum rows to return (clamped to 1..=200 inside the store).
    pub limit: u32,
    /// Opaque cursor from the previous page.
    pub cursor: Option<String>,
}

impl Default for UnifiedQuery {
    fn default() -> Self {
        Self {
            role: FolderRole::Inbox,
            account_ids: Vec::new(),
            mailbox_id: None,
            unread_only: false,
            flagged_only: false,
            has_attachments_only: false,
            search: None,
            collapse_threads: true,
            limit: 50,
            cursor: None,
        }
    }
}

impl UnifiedQuery {
    pub fn unified_inbox() -> Self {
        Self::default()
    }
}

/// A page of summaries ordered by newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxPage {
    pub items: Vec<MessageSummary>,
    /// Pass back as `UnifiedQuery::cursor` to fetch the next page.
    pub next_cursor: Option<String>,
    /// Number of conversations (or messages when not collapsed) matching the filter.
    pub total: u32,
}

/// A decoded pagination cursor. Encoded as `"{date_epoch}:{id}"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageCursor {
    pub date_epoch: i64,
    pub id: i64,
}

impl PageCursor {
    pub fn encode(&self) -> String {
        format!("{}:{}", self.date_epoch, self.id)
    }

    pub fn decode(value: &str) -> Option<Self> {
        let (date, id) = value.trim().split_once(':')?;
        Some(Self {
            date_epoch: date.parse().ok()?,
            id: id.parse().ok()?,
        })
    }
}

/// Account overview shown in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountOverview {
    pub account: crate::account::Account,
    pub unread: u32,
    pub total: u32,
    pub last_synced_at: Option<DateTime<Utc>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_round_trip() {
        let c = PageCursor {
            date_epoch: 1_700_000_000,
            id: 42,
        };
        assert_eq!(PageCursor::decode(&c.encode()), Some(c));
        assert_eq!(PageCursor::decode("garbage"), None);
        assert_eq!(PageCursor::decode("1:2:3"), None);
    }
}
