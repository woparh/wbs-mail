//! Sync orchestration and the headless mail engine for WBS Mail.
//!
//! - [`Engine`] ties together the SQLite [`wbs_mail_store::Store`], a secret store and a
//!   [`MailBackend`];
//! - [`ImapBackend`] talks to real IMAP/SMTP servers through `wbs-mail-protocol`;
//! - [`MockBackend`] is an in-memory server with identical semantics, used by tests and the
//!   built-in desktop demo.

pub mod account;
pub mod backend;
pub mod demo;
pub mod engine;
pub mod error;
pub mod imap_backend;
pub mod mock;

pub use account::{account_id_for_email, build_account, build_custom_account};
pub use backend::{
    MailBackend, MailboxSyncRequest, MailboxSyncResult, OpApplyResult, SyncRequest, SyncResponse,
};
pub use engine::{ArrivalNotice, Engine, FlushOutboxReport, SyncReport};
pub use error::{SyncError, SyncResult};
pub use imap_backend::ImapBackend;
pub use mock::{MockBackend, RawEmailSpec, raw_email};
