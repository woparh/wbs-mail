//! The headless mail engine: synchronizes accounts into the local store and executes actions.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use wbs_mail_domain::{
    Account, AccountOverview, Address, AuthKind, FolderRole, InboxPage, Mailbox, MessageDetail,
    MessageSummary, OAuthProviderKind, SendDraft, SendReceipt, UnifiedQuery, preset_for,
};
use wbs_mail_protocol::{
    OAuthConfig, OAuthTokens, ProtocolError, Secret, SharedSecretStore, account_secret_key,
    build_outgoing_mime, html_to_text, make_snippet, parse_message, refresh_oauth_tokens,
};
use wbs_mail_store::{FlagChange, OutboxItem, PendingOp, Store};

use crate::backend::{MailBackend, MailboxSyncRequest, OpApplyResult, SyncRequest};
use crate::error::{SyncError, SyncResult};

/// Summary of one account synchronization pass.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncReport {
    pub account_id: String,
    pub mailboxes_synced: u32,
    pub new_messages: u32,
    pub flags_updated: u32,
    pub removed_messages: u32,
    /// Offline operations applied on the server during this pass (including moot ones).
    pub pending_applied: u32,
    pub pending_failed: u32,
    /// Non-fatal problems (per-folder errors, failed operations).
    pub errors: Vec<String>,
    pub synced_at: Option<DateTime<Utc>>,
    /// Freshly inserted unread Inbox messages of this pass, in the order they were stored.
    /// Used by the shell to raise "new mail" notifications without re-querying the store.
    #[serde(default)]
    pub new_arrivals: Vec<ArrivalNotice>,
}

/// Concise metadata of one newly arrived unread Inbox message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArrivalNotice {
    pub message_id: i64,
    pub account_id: String,
    pub account_email: String,
    pub account_name: String,
    pub account_color: String,
    pub mailbox_id: String,
    pub from_name: String,
    pub from_email: String,
    pub subject: String,
    pub snippet: String,
    pub has_attachments: bool,
}

/// Result of flushing the outbox.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlushOutboxReport {
    pub sent: u32,
    pub failed: u32,
    pub remaining: u32,
}

#[derive(Debug, Clone)]
struct FolderView {
    uidvalidity: u32,
    uids: HashSet<u32>,
}

/// Orchestrates store, secret store and a [`MailBackend`].
pub struct Engine {
    /// `rusqlite::Connection` is `Send` but not `Sync`; the mutex makes the engine shareable
    /// between Tauri commands and async tasks. Locks are never held across `.await` points.
    store: Arc<Mutex<Store>>,
    secrets: SharedSecretStore,
    backend: Arc<dyn MailBackend>,
    prefetch_bodies: usize,
    prefetch_max_bytes: u32,
}

impl Engine {
    pub fn new(store: Store, secrets: SharedSecretStore, backend: Arc<dyn MailBackend>) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
            secrets,
            backend,
            prefetch_bodies: 8,
            prefetch_max_bytes: 256 * 1024,
        }
    }

    /// Adjusts automatic body prefetch for new messages (`bodies = 0` disables it).
    pub fn with_prefetch(mut self, bodies: usize, max_bytes: u32) -> Self {
        self.prefetch_bodies = bodies;
        self.prefetch_max_bytes = max_bytes;
        self
    }

    /// Locks the local store for a direct query. The guard must not be held across `.await`.
    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn secret_store(&self) -> &SharedSecretStore {
        &self.secrets
    }

    pub fn backend(&self) -> &Arc<dyn MailBackend> {
        &self.backend
    }

    // ----- Accounts -----

    /// Persists account settings and puts the secret into the secret store.
    ///
    /// The secret is stored first so a failing keychain never leaves a half-connected account in
    /// SQLite; if the account row cannot be written, the fresh secret is removed again.
    pub fn add_account(&self, account: &Account, secret: &Secret) -> SyncResult<()> {
        let key = account_secret_key(&account.id);
        self.secrets.set(&key, secret)?;
        if let Err(error) = self.store().upsert_account(account) {
            let _ = self.secrets.delete(&key);
            return Err(error.into());
        }
        Ok(())
    }

    pub fn remove_account(&self, account_id: &str) -> SyncResult<bool> {
        let removed = self.store().remove_account(account_id)?;
        self.secrets.delete(&account_secret_key(account_id))?;
        Ok(removed)
    }

    pub fn list_accounts(&self) -> SyncResult<Vec<AccountOverview>> {
        Ok(self.store().list_account_overviews()?)
    }

    pub fn list_mailboxes(&self, account_id: &str) -> SyncResult<Vec<Mailbox>> {
        Ok(self.store().list_mailboxes(account_id)?)
    }

    fn account_secret(&self, account_id: &str) -> SyncResult<(Account, Secret)> {
        let account = self
            .store()
            .get_account(account_id)?
            .ok_or_else(|| SyncError::NotFound(format!("account {account_id} not found")))?;
        let secret = self
            .secrets
            .get(&account_secret_key(account_id))?
            .ok_or_else(|| SyncError::Auth("для аккаунта не сохранён пароль или токен".into()))?;
        Ok((account, secret))
    }

    /// Returns account settings and a usable secret. OAuth access tokens that are expired (or
    /// about to expire) are refreshed with the stored refresh token before any server call.
    async fn fresh_account_secret(&self, account_id: &str) -> SyncResult<(Account, Secret)> {
        let (account, secret) = self.account_secret(account_id)?;
        if account.auth_kind != AuthKind::OAuth2 {
            return Ok((account, secret));
        }
        // Invalid token bundles are passed through so the backend reports a clear OAuth error.
        let Ok(tokens) = OAuthTokens::decode(&secret) else {
            return Ok((account, secret));
        };
        if !oauth_needs_refresh(&tokens, Utc::now()) {
            return Ok((account, secret));
        }
        let fresh = self.refresh_oauth_secret(&account, &tokens).await?;
        Ok((account, fresh))
    }

    async fn refresh_oauth_secret(
        &self,
        account: &Account,
        tokens: &OAuthTokens,
    ) -> SyncResult<Secret> {
        let provider: OAuthProviderKind =
            preset_for(account.provider).oauth_provider.ok_or_else(|| {
                SyncError::Unsupported("OAuth не поддерживается для этого провайдера".into())
            })?;
        let refresh = tokens.refresh_token.clone().ok_or_else(|| {
            SyncError::Auth("провайдер не выдал refresh token, войдите заново".into())
        })?;
        let config = OAuthConfig::for_provider(provider)?;
        let fresh = refresh_oauth_tokens(&config, &refresh, &tokens.scopes).await?;
        // Keep previously granted scopes if the server omitted them (handled in refresh_oauth_tokens).
        let encoded = fresh.encode();
        self.secrets
            .set(&account_secret_key(&account.id), &encoded)?;
        Ok(encoded)
    }

    /// Seeds the built-in demo accounts (idempotent) and syncs them.
    pub async fn seed_demo(&self) -> SyncResult<Vec<SyncReport>> {
        let mut reports = Vec::new();
        for account in crate::demo::demo_accounts() {
            self.store().upsert_account(&account)?;
            self.secrets.set(
                &account_secret_key(&account.id),
                &Secret::new(crate::demo::DEMO_SECRET),
            )?;
            reports.push(self.sync_account(&account.id).await?);
        }
        Ok(reports)
    }

    // ----- Synchronization -----

    /// Full synchronization of one account: folder list, flags, new mail, pruning, then replay
    /// of queued offline operations (and a refresh pass if anything was applied).
    pub async fn sync_account(&self, account_id: &str) -> SyncResult<SyncReport> {
        let (account, secret) = self.fresh_account_secret(account_id).await?;
        let remote = self.backend.list_mailboxes(&account, &secret).await?;
        for mailbox in &remote {
            self.store()
                .upsert_mailbox(account_id, &mailbox.name, mailbox.role)?;
        }
        let mailboxes = self.store().list_mailboxes(account_id)?;
        let mut report = SyncReport {
            account_id: account_id.to_string(),
            ..Default::default()
        };
        if mailboxes.is_empty() {
            report.synced_at = Some(Utc::now());
            return Ok(report);
        }

        let views = self
            .pull(&account, &secret, &mailboxes, &mut report)
            .await?;
        let applied = self
            .replay_pending(&account, &secret, &views, &mut report)
            .await?;
        if applied > 0 {
            // Refresh so that moves/deletes queued locally are reflected in every folder view.
            let fresh = self.store().list_mailboxes(account_id)?;
            let mut refresh = SyncReport::default();
            self.pull(&account, &secret, &fresh, &mut refresh).await?;
            report.errors.extend(refresh.errors);
        }
        report.synced_at = Some(Utc::now());
        Ok(report)
    }

    /// Fetches all folders, applies results to the store and returns the remote UID views.
    async fn pull(
        &self,
        account: &Account,
        secret: &Secret,
        mailboxes: &[Mailbox],
        report: &mut SyncReport,
    ) -> SyncResult<HashMap<String, FolderView>> {
        // Queued local operations must survive this pull:
        // - flag changes are optimistic, so stale server flags must not overwrite them;
        // - messages with a queued move/delete were already removed from their source folder
        //   locally, so they must not be re-downloaded as "new" before the operation is replayed.
        let pending = self.store().list_pending_ops(&account.id)?;
        let mut pending_flag_uids: HashSet<(String, u32)> = HashSet::new();
        let mut hidden_by_pending: HashMap<String, Vec<u32>> = HashMap::new();
        for op in &pending {
            match op.kind.as_str() {
                "move" | "delete" => hidden_by_pending
                    .entry(op.mailbox_id.clone())
                    .or_default()
                    .push(op.uid),
                _ => {
                    pending_flag_uids.insert((op.mailbox_id.clone(), op.uid));
                }
            }
        }

        let mut request = SyncRequest {
            mailboxes: Vec::with_capacity(mailboxes.len()),
            prefetch_bodies: self.prefetch_bodies,
            prefetch_max_bytes: self.prefetch_max_bytes,
        };
        for mailbox in mailboxes {
            let mut known_uids: Vec<u32> = self
                .store()
                .list_placement_states(&mailbox.id)?
                .into_iter()
                .map(|p| p.uid)
                .collect();
            if let Some(hidden) = hidden_by_pending.get(&mailbox.id) {
                known_uids.extend(hidden.iter().copied());
                known_uids.sort_unstable();
                known_uids.dedup();
            }
            request.mailboxes.push(MailboxSyncRequest {
                name: mailbox.name.clone(),
                local_uidvalidity: mailbox.uidvalidity,
                known_uids,
            });
        }

        let response = self.backend.sync(account, secret, &request).await?;
        for (mailbox, error) in &response.errors {
            report.errors.push(format!("{mailbox}: {error}"));
        }
        let by_name: HashMap<&str, &Mailbox> =
            mailboxes.iter().map(|m| (m.name.as_str(), m)).collect();
        let mut views = HashMap::new();

        for result in &response.mailboxes {
            let Some(mailbox) = by_name.get(result.name.as_str()) else {
                continue;
            };
            if let Some(previous) = mailbox.uidvalidity
                && previous != result.uidvalidity
            {
                // UIDVALIDITY changed: cached UIDs (and operations referencing them, which
                // reset_mailbox also drops) are no longer valid.
                self.store().reset_mailbox(&mailbox.id)?;
            }
            let mut flags_updated = 0u32;
            for update in &result.flag_updates {
                if pending_flag_uids.contains(&(mailbox.id.clone(), update.uid)) {
                    continue;
                }
                if self.store().update_flags_from_server(
                    &mailbox.id,
                    result.uidvalidity,
                    update.uid,
                    update.flags,
                    update.modseq,
                )? {
                    flags_updated += 1;
                }
            }
            let outcomes = self.store().upsert_incoming_batch(
                &account.id,
                &mailbox.id,
                &result.new_messages,
            )?;
            let new_messages = outcomes.iter().filter(|o| o.inserted).count() as u32;
            if mailbox.role == FolderRole::Inbox && new_messages > 0 {
                for (incoming, outcome) in result.new_messages.iter().zip(outcomes.iter()) {
                    if !outcome.inserted
                        || incoming.flags.seen
                        || incoming.flags.draft
                        || incoming.flags.deleted
                    {
                        continue;
                    }
                    let parsed = &incoming.parsed;
                    let from = parsed.from.as_ref();
                    let (from_name, from_email) = match from {
                        Some(address) => {
                            (address.display_name().to_string(), address.email.clone())
                        }
                        None => ("Неизвестный отправитель".to_string(), String::new()),
                    };
                    let subject = parsed.subject.trim();
                    let snippet = if !parsed.snippet.trim().is_empty() {
                        parsed.snippet.trim().to_string()
                    } else {
                        parsed
                            .body_text
                            .as_deref()
                            .map(make_snippet)
                            .unwrap_or_default()
                    };
                    report.new_arrivals.push(ArrivalNotice {
                        message_id: outcome.message_id,
                        account_id: account.id.clone(),
                        account_email: account.email.clone(),
                        account_name: account.display_name.clone(),
                        account_color: account.color.clone(),
                        mailbox_id: mailbox.id.clone(),
                        from_name,
                        from_email,
                        subject: if subject.is_empty() {
                            "Без темы".to_string()
                        } else {
                            subject.to_string()
                        },
                        snippet,
                        has_attachments: parsed.has_attachments,
                    });
                }
            }
            let removed =
                self.store()
                    .prune_mailbox(&mailbox.id, result.uidvalidity, &result.all_uids)?;
            self.store().update_mailbox_sync_state(
                &mailbox.id,
                Some(result.uidvalidity),
                result.uidnext,
                result.highest_modseq,
                Utc::now(),
            )?;

            report.mailboxes_synced += 1;
            report.new_messages += new_messages;
            report.flags_updated += flags_updated;
            report.removed_messages += removed as u32;
            views.insert(
                mailbox.id.clone(),
                FolderView {
                    uidvalidity: result.uidvalidity,
                    uids: result.all_uids.iter().copied().collect(),
                },
            );
        }
        Ok(views)
    }

    /// Replays queued local operations against the backend. Returns how many became effective
    /// in this pass (used to decide whether a refresh sync is needed).
    async fn replay_pending(
        &self,
        account: &Account,
        secret: &Secret,
        views: &HashMap<String, FolderView>,
        report: &mut SyncReport,
    ) -> SyncResult<u32> {
        let pending = self.store().list_pending_ops(&account.id)?;
        let mut applicable: Vec<PendingOp> = Vec::new();
        let mut effective_moot = 0u32;
        for op in pending {
            let Some(view) = views.get(&op.mailbox_id) else {
                // Folder was not synchronized in this pass: keep the operation for later.
                continue;
            };
            if view.uidvalidity != op.uidvalidity || !view.uids.contains(&op.uid) {
                // Either UIDVALIDITY changed (the operation no longer applies) or the UID has
                // already vanished from the mailbox, meaning the move/delete already took effect.
                self.store().remove_pending_op(op.id)?;
                report.pending_applied += 1;
                effective_moot += 1;
                continue;
            }
            applicable.push(op);
        }
        if applicable.is_empty() {
            return Ok(effective_moot);
        }

        let results = self.backend.apply_ops(account, secret, &applicable).await;
        let mut by_id: HashMap<i64, OpApplyResult> =
            results.into_iter().map(|r| (r.op_id, r)).collect();
        let mut applied_now = 0u32;
        for op in &applicable {
            let Some(outcome) = by_id.remove(&op.id) else {
                // Not attempted (the backend stopped early): keep it and the rest pending.
                break;
            };
            match outcome.result {
                Ok(()) => {
                    self.store().remove_pending_op(op.id)?;
                    report.pending_applied += 1;
                    applied_now += 1;
                }
                Err(error) => {
                    report.pending_failed += 1;
                    report.errors.push(format!(
                        "Не удалось применить действие «{}» к письму UID {}: {error}",
                        op.kind, op.uid
                    ));
                    if error.is_connection_failure() {
                        break;
                    }
                }
            }
        }
        Ok(applied_now + effective_moot)
    }

    /// Refreshes an OAuth 2.0 access token from the stored refresh token, regardless of expiry.
    pub async fn refresh_oauth_account(&self, account_id: &str) -> SyncResult<()> {
        let (account, secret) = self.account_secret(account_id)?;
        if account.auth_kind != AuthKind::OAuth2 {
            return Ok(());
        }
        let tokens = OAuthTokens::decode(&secret)?;
        let _ = self.refresh_oauth_secret(&account, &tokens).await?;
        Ok(())
    }

    // ----- Reading -----

    pub fn unified_inbox(&self, query: &UnifiedQuery) -> SyncResult<InboxPage> {
        Ok(self.store().list_messages(query)?)
    }

    /// Loads a message; downloads its body on demand when only headers are cached.
    pub async fn open_message(&self, message_id: i64) -> SyncResult<Option<MessageDetail>> {
        let Some(detail) = self.store().get_message_detail(message_id, None)? else {
            return Ok(None);
        };
        if detail.has_body {
            return Ok(Some(detail));
        }
        let summary = &detail.summary;
        let (account, secret) = self.fresh_account_secret(&summary.account_id).await?;
        let raw = self
            .backend
            .fetch_body(&account, &secret, &summary.mailbox_name, summary.uid)
            .await?;
        let parsed = parse_message(&raw, false)?;
        self.store().update_message_body(message_id, &parsed)?;
        Ok(self
            .store()
            .get_message_detail(message_id, Some(&summary.mailbox_id))?)
    }

    // ----- Local actions (queued for the server) -----

    /// Locally marks a message read/unread and queues the IMAP flag operation.
    pub fn mark_seen(
        &self,
        message_id: i64,
        mailbox_id: &str,
        seen: bool,
    ) -> SyncResult<Option<PendingOp>> {
        Ok(self
            .store()
            .set_flag_local(message_id, mailbox_id, FlagChange::Seen, seen)?)
    }

    pub fn mark_flagged(
        &self,
        message_id: i64,
        mailbox_id: &str,
        flagged: bool,
    ) -> SyncResult<Option<PendingOp>> {
        Ok(self
            .store()
            .set_flag_local(message_id, mailbox_id, FlagChange::Flagged, flagged)?)
    }

    pub fn mark_answered(
        &self,
        message_id: i64,
        mailbox_id: &str,
        answered: bool,
    ) -> SyncResult<Option<PendingOp>> {
        Ok(self
            .store()
            .set_flag_local(message_id, mailbox_id, FlagChange::Answered, answered)?)
    }

    fn message_summary(&self, message_id: i64, mailbox_id: &str) -> SyncResult<MessageSummary> {
        let detail = self
            .store()
            .get_message_detail(message_id, Some(mailbox_id))?
            .ok_or_else(|| {
                SyncError::NotFound(format!("message {message_id} not found in {mailbox_id}"))
            })?;
        Ok(detail.summary)
    }

    /// Archives a message: to the `Archive` folder, or to `All Mail` for Gmail-style accounts
    /// that label mail instead of moving it.
    pub fn archive(&self, message_id: i64, mailbox_id: &str) -> SyncResult<Option<PendingOp>> {
        let summary = self.message_summary(message_id, mailbox_id)?;
        if summary.mailbox_role == FolderRole::Archive {
            return Ok(None);
        }
        // Lookups are bound to locals first: a guard returned by `store()` must never stay
        // alive while another `store()` call is evaluated (that would deadlock the mutex).
        let archive_mailbox = self
            .store()
            .find_mailbox_by_role(&summary.account_id, FolderRole::Archive)?;
        let all_mailbox = self
            .store()
            .find_mailbox_by_role(&summary.account_id, FolderRole::All)?;
        let destination = match archive_mailbox {
            Some(mailbox) if mailbox.id != mailbox_id => Some(mailbox),
            _ => match all_mailbox {
                Some(mailbox) if mailbox.id != mailbox_id => Some(mailbox),
                _ => None,
            },
        };
        let Some(destination) = destination else {
            return Err(SyncError::Unsupported(
                "в этом аккаунте нет папки «Архив» или «Вся почта»".into(),
            ));
        };
        Ok(self
            .store()
            .move_message_local(message_id, mailbox_id, &destination.id)?)
    }

    /// Moves a message to Trash. From Trash (or when the account has no Trash folder) the
    /// message is deleted permanently, as mail clients conventionally do.
    pub fn trash(&self, message_id: i64, mailbox_id: &str) -> SyncResult<Option<PendingOp>> {
        let summary = self.message_summary(message_id, mailbox_id)?;
        let trash_mailbox = self
            .store()
            .find_mailbox_by_role(&summary.account_id, FolderRole::Trash)?;
        if let Some(trash) = trash_mailbox
            && trash.id != mailbox_id
        {
            return Ok(self
                .store()
                .move_message_local(message_id, mailbox_id, &trash.id)?);
        }
        Ok(self
            .store()
            .delete_placement_local(message_id, mailbox_id)?)
    }

    /// Permanently deletes a message placement (and queues `\\Deleted` + EXPUNGE).
    pub fn delete_forever(
        &self,
        message_id: i64,
        mailbox_id: &str,
    ) -> SyncResult<Option<PendingOp>> {
        let _ = self.message_summary(message_id, mailbox_id)?;
        Ok(self
            .store()
            .delete_placement_local(message_id, mailbox_id)?)
    }

    // ----- Sending -----

    /// Sends a message now, or queues it in the outbox when the server is unreachable.
    pub async fn send(&self, account_id: &str, draft: SendDraft) -> SyncResult<SendReceipt> {
        let (account, secret) = self.fresh_account_secret(account_id).await?;
        let from = Address::new(Some(account.display_name.clone()), account.email.clone());
        let recipients: Vec<String> = draft
            .to
            .iter()
            .chain(draft.cc.iter())
            .chain(draft.bcc.iter())
            .map(|a| a.email.trim().to_string())
            .filter(|e| !e.is_empty())
            .collect();
        let (raw, message_id_header) = build_outgoing_mime(&from, &draft)?;

        match self
            .backend
            .send(&account, &secret, &account.email, &recipients, &raw)
            .await
        {
            Ok(accepted) => {
                self.best_effort_sent_copy(&account, &secret, &raw).await;
                Ok(SendReceipt {
                    message_id_header,
                    accepted,
                    queued: false,
                })
            }
            Err(error) if error.is_transient() => {
                let preview = outgoing_preview(&draft);
                self.store().enqueue_outbox(
                    account_id,
                    &raw,
                    &account.email,
                    &draft.to,
                    &draft.cc,
                    &draft.bcc,
                    &draft.subject,
                    &preview,
                )?;
                Ok(SendReceipt {
                    message_id_header,
                    accepted: Vec::new(),
                    queued: true,
                })
            }
            Err(error) => Err(error),
        }
    }

    async fn best_effort_sent_copy(&self, account: &Account, secret: &Secret, raw: &[u8]) {
        if let Err(error) = self.backend.save_sent_copy(account, secret, raw).await {
            tracing::warn!(account = %account.id, %error, "could not save a copy to Sent");
        }
    }

    pub fn outbox(&self, account_id: Option<&str>) -> SyncResult<Vec<OutboxItem>> {
        Ok(self.store().list_outbox(account_id)?)
    }

    /// Tries to send every queued message; failures stay queued with an incremented attempt count.
    pub async fn flush_outbox(&self, account_id: Option<&str>) -> SyncResult<FlushOutboxReport> {
        let items = self.store().list_outbox(account_id)?;
        let mut report = FlushOutboxReport::default();
        for item in &items {
            let pair = self.fresh_account_secret(&item.account_id).await;
            let (account, secret) = match pair {
                Ok(pair) => pair,
                Err(error) => {
                    self.store()
                        .mark_outbox_failed(item.id, &error.to_string())?;
                    report.failed += 1;
                    continue;
                }
            };
            let recipients: Vec<String> = item
                .to_addrs
                .iter()
                .chain(item.cc_addrs.iter())
                .chain(item.bcc_addrs.iter())
                .cloned()
                .collect();
            match self
                .backend
                .send(
                    &account,
                    &secret,
                    &item.from_addr,
                    &recipients,
                    &item.raw_mime,
                )
                .await
            {
                Ok(_) => {
                    self.store().mark_outbox_sent(item.id)?;
                    self.best_effort_sent_copy(&account, &secret, &item.raw_mime)
                        .await;
                    report.sent += 1;
                }
                Err(error) => {
                    self.store()
                        .mark_outbox_failed(item.id, &error.to_string())?;
                    report.failed += 1;
                }
            }
        }
        report.remaining = self.store().list_outbox(account_id)?.len() as u32;
        Ok(report)
    }
}

fn outgoing_preview(draft: &SendDraft) -> String {
    if !draft.body_text.trim().is_empty() {
        return make_snippet(&draft.body_text);
    }
    if let Some(html) = &draft.body_html {
        return html_to_text(html)
            .map(|text| make_snippet(&text))
            .unwrap_or_default();
    }
    String::new()
}

/// Maps a protocol error to an engine error. Exposed for the CLI and app layers.
pub fn map_protocol_error(error: ProtocolError) -> SyncError {
    SyncError::from_protocol(error)
}

/// OAuth access tokens are refreshed two minutes before their recorded expiry.
fn oauth_needs_refresh(tokens: &OAuthTokens, now: DateTime<Utc>) -> bool {
    tokens.is_expired(now, Duration::seconds(120))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(expires_at: Option<DateTime<Utc>>) -> OAuthTokens {
        OAuthTokens {
            access_token: Secret::new("access"),
            refresh_token: Some(Secret::new("refresh")),
            expires_at,
            scopes: vec!["mail".into()],
            token_type: "Bearer".into(),
        }
    }

    #[test]
    fn oauth_tokens_are_refreshed_before_expiry() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).expect("timestamp");
        assert!(!oauth_needs_refresh(&tokens(None), now));
        assert!(!oauth_needs_refresh(
            &tokens(Some(now + Duration::seconds(121))),
            now
        ));
        assert!(oauth_needs_refresh(
            &tokens(Some(now + Duration::seconds(120))),
            now
        ));
        assert!(oauth_needs_refresh(
            &tokens(Some(now - Duration::seconds(1))),
            now
        ));
    }
}
