use std::sync::Arc;

use chrono::{Duration, Utc};
use wbs_mail_domain::{
    Account, Address, AuthKind, FolderRole, MessageFlags, OutgoingAttachment, ProviderKind,
    SendDraft, UnifiedQuery,
};
use wbs_mail_protocol::{MemorySecretStore, Secret, SecretStore, account_secret_key};
use wbs_mail_store::Store;
use wbs_mail_sync::{Engine, MockBackend, RawEmailSpec, SyncError, build_account, demo, raw_email};

fn harness() -> (Engine, Arc<MockBackend>, Arc<MemorySecretStore>) {
    let store = Store::open_in_memory().expect("store");
    let secrets = Arc::new(MemorySecretStore::new());
    let backend = Arc::new(MockBackend::new());
    let engine = Engine::new(store, secrets.clone(), backend.clone());
    (engine, backend, secrets)
}

fn account_for(provider: ProviderKind, email: &str) -> Account {
    build_account(
        provider,
        email,
        "Тестовый Аккаунт",
        AuthKind::AppPassword,
        Utc::now(),
    )
    .expect("build account")
}

fn simple_raw(subject: &str, mid: &str, body: &str, date_epoch: i64) -> Vec<u8> {
    raw_email(&RawEmailSpec {
        from_name: "Анна Соколова",
        from_email: "anna@example.org",
        to_name: "Тестовый Аккаунт",
        to_email: "test@yandex.ru",
        subject,
        date_epoch,
        text: body,
        html: None,
        attachment: None,
        message_id: mid,
        in_reply_to: None,
        references: &[],
    })
}

fn unseen() -> MessageFlags {
    MessageFlags::default()
}

fn seen() -> MessageFlags {
    MessageFlags {
        seen: true,
        ..Default::default()
    }
}

#[tokio::test]
async fn demo_seed_populates_four_accounts_unified_inbox_and_threads() {
    let secrets = Arc::new(MemorySecretStore::new());
    let backend = Arc::new(demo::demo_backend());
    let engine = Engine::new(Store::open_in_memory().expect("store"), secrets, backend);

    let reports = engine.seed_demo().await.expect("seed demo");
    assert_eq!(reports.len(), 4);
    for report in &reports {
        assert!(
            report.mailboxes_synced >= 4,
            "account {} synced {} folders",
            report.account_id,
            report.mailboxes_synced
        );
        assert!(
            report.new_messages > 0,
            "account {} has no new messages",
            report.account_id
        );
        assert!(
            report.errors.is_empty(),
            "unexpected errors: {:?}",
            report.errors
        );
        assert!(report.synced_at.is_some());
    }

    let accounts = engine.list_accounts().expect("accounts");
    assert_eq!(accounts.len(), 4);
    let total_unread: u32 = accounts.iter().map(|a| a.unread).sum();
    // Gmail: 3 unread in INBOX, Яндекс: 1, VK Mail: 1, Outlook: 1.
    assert_eq!(total_unread, 6, "total unread");
    assert!(accounts.iter().all(|a| a.last_synced_at.is_some()));
    assert_eq!(
        accounts
            .iter()
            .map(|a| a.account.provider)
            .collect::<Vec<_>>(),
        vec![
            ProviderKind::Gmail,
            ProviderKind::Yandex,
            ProviderKind::VkMail,
            ProviderKind::Outlook
        ]
    );

    // Unified inbox: all four accounts, newest first, conversations collapsed.
    let inbox = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox");
    assert!(inbox.total >= 10, "inbox total = {}", inbox.total);
    let accounts_in_inbox: std::collections::HashSet<&str> =
        inbox.items.iter().map(|m| m.account_id.as_str()).collect();
    assert_eq!(accounts_in_inbox.len(), 4);
    assert!(
        inbox.items.windows(2).all(|w| w[0].date >= w[1].date),
        "inbox must be sorted newest first"
    );

    // The Gmail design conversation contains the original and the reply (2 in Inbox, 1 in Sent).
    let design = inbox
        .items
        .iter()
        .find(|m| m.subject.contains("Макет нового инбокса"))
        .expect("design thread in inbox");
    assert_eq!(design.account_id, demo::GMAIL_ID);
    assert_eq!(design.thread_count, 2);
    assert_eq!(design.thread_unread, 1);
    assert!(design.flags.flagged);
    assert!(!design.flags.seen, "newest message of the thread is unread");

    let flat = engine
        .unified_inbox(&UnifiedQuery {
            collapse_threads: false,
            limit: 200,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("flat inbox");
    assert!(
        flat.total > inbox.total,
        "flat view must show more rows than collapsed view"
    );

    // Per-account filter and folder roles.
    let gmail_only = engine
        .unified_inbox(&UnifiedQuery {
            account_ids: vec![demo::GMAIL_ID.into()],
            ..UnifiedQuery::unified_inbox()
        })
        .expect("gmail only");
    assert!(
        gmail_only
            .items
            .iter()
            .all(|m| m.account_id == demo::GMAIL_ID)
    );
    assert!(gmail_only.total >= 5);

    let yandex_archive = engine
        .unified_inbox(&UnifiedQuery {
            role: FolderRole::Archive,
            account_ids: vec![demo::YANDEX_ID.into()],
            ..UnifiedQuery::unified_inbox()
        })
        .expect("yandex archive");
    assert_eq!(yandex_archive.total, 1);
    assert!(yandex_archive.items[0].subject.contains("Договор аренды"));

    let outlook_folders = engine.list_mailboxes(demo::OUTLOOK_ID).expect("mailboxes");
    let roles: Vec<FolderRole> = outlook_folders.iter().map(|m| m.role).collect();
    for role in [
        FolderRole::Inbox,
        FolderRole::Sent,
        FolderRole::Drafts,
        FolderRole::Trash,
        FolderRole::Junk,
        FolderRole::Archive,
    ] {
        assert!(roles.contains(&role), "missing role {role:?} in {roles:?}");
    }

    // Full-text search over Cyrillic bodies and senders.
    let found = engine
        .unified_inbox(&UnifiedQuery {
            search: Some("контроллер".into()),
            ..UnifiedQuery::unified_inbox()
        })
        .expect("search");
    assert_eq!(found.total, 1);
    assert!(found.items[0].subject.contains("WB-Controller"));
    let by_sender = engine
        .unified_inbox(&UnifiedQuery {
            search: Some("соколова".into()),
            ..UnifiedQuery::unified_inbox()
        })
        .expect("search sender");
    assert!(by_sender.total >= 1);
    assert!(
        by_sender
            .items
            .iter()
            .all(|m| m.account_id == demo::GMAIL_ID)
    );

    // Attachments survive MIME parsing.
    let with_attachment = engine
        .unified_inbox(&UnifiedQuery {
            has_attachments_only: true,
            collapse_threads: false,
            limit: 100,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("attachments");
    // Inbox attachments: design notes (Gmail), hosting invoice (Gmail), firmware changelog
    // (Яндекс), banner preview (VK Mail).
    assert_eq!(with_attachment.total, 4, "attachment count");

    // Opening a prefetched message returns its body without another server call.
    let detail = engine
        .open_message(design.id)
        .await
        .expect("open")
        .expect("message exists");
    assert!(detail.has_body);
    assert!(
        detail.body_text.contains("Собрала третий вариант макета"),
        "body = {}",
        detail.body_text
    );
    assert_eq!(detail.attachments.len(), 1);
    assert_eq!(detail.attachments[0].filename, "заметки-к-макету.txt");

    // Seeding again must not duplicate messages (dedupe by Message-ID).
    let second = engine.seed_demo().await.expect("seed again");
    assert_eq!(second.iter().map(|r| r.new_messages).sum::<u32>(), 0);
    assert_eq!(
        engine
            .unified_inbox(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .total,
        inbox.total
    );
}

#[tokio::test]
async fn flags_are_optimistic_queued_then_replayed() {
    let (engine, backend, _secrets) = harness();
    let account = account_for(ProviderKind::Yandex, "test@yandex.ru");
    backend.insert_account(
        &account.id,
        &[("INBOX", FolderRole::Inbox), ("Архив", FolderRole::Archive)],
    );
    let now = Utc::now();
    let uid = backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw("Письмо", "<flag-1@test>", "тело письма", now.timestamp()),
            unseen(),
            now,
        )
        .expect("push");
    engine
        .add_account(&account, &Secret::new("app-password"))
        .expect("add account");
    engine.sync_account(&account.id).await.expect("sync");

    let page = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox");
    assert_eq!(page.total, 1);
    let msg = &page.items[0];
    assert!(!msg.flags.seen);
    let mailbox_id = msg.mailbox_id.clone();
    let message_id = msg.id;

    // Local change is visible immediately and queued.
    let op = engine
        .mark_seen(message_id, &mailbox_id, true)
        .expect("mark seen")
        .expect("op queued");
    assert_eq!(op.kind, "seen");
    assert!(
        engine
            .unified_inbox(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .items[0]
            .flags
            .seen
    );
    assert_eq!(
        engine
            .store()
            .count_pending_ops(Some(&account.id))
            .expect("pending"),
        1
    );
    assert!(
        !backend
            .message_flags(&account.id, "INBOX", uid)
            .expect("flag")
            .seen,
        "server not yet updated"
    );

    // Sync replays the queued flag and clears the queue.
    let report = engine.sync_account(&account.id).await.expect("sync");
    assert!(report.pending_applied >= 1);
    assert_eq!(report.pending_failed, 0);
    assert_eq!(
        engine
            .store()
            .count_pending_ops(Some(&account.id))
            .expect("pending"),
        0
    );
    assert!(
        backend
            .message_flags(&account.id, "INBOX", uid)
            .expect("flag")
            .seen
    );

    // A change made by another client is pulled back.
    backend.set_flags(&account.id, "INBOX", uid, unseen());
    let report = engine.sync_account(&account.id).await.expect("sync");
    assert!(report.flags_updated >= 1);
    assert!(
        !engine
            .unified_inbox(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .items[0]
            .flags
            .seen
    );

    // Star and un-star.
    engine
        .mark_flagged(message_id, &mailbox_id, true)
        .expect("star");
    assert!(
        engine
            .unified_inbox(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .items[0]
            .flags
            .flagged
    );
    engine.sync_account(&account.id).await.expect("sync star");
    assert!(
        backend
            .message_flags(&account.id, "INBOX", uid)
            .expect("flag")
            .flagged
    );
    let flagged = engine
        .unified_inbox(&UnifiedQuery {
            flagged_only: true,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("flagged");
    assert_eq!(flagged.total, 1);

    engine
        .mark_flagged(message_id, &mailbox_id, false)
        .expect("unstar");
    engine.sync_account(&account.id).await.expect("sync unstar");
    assert!(
        !backend
            .message_flags(&account.id, "INBOX", uid)
            .expect("flag")
            .flagged
    );
}

#[tokio::test]
async fn archive_moves_to_archive_folder_and_replays_move() {
    let (engine, backend, _secrets) = harness();
    let account = account_for(ProviderKind::Yandex, "test@yandex.ru");
    backend.insert_account(
        &account.id,
        &[
            ("INBOX", FolderRole::Inbox),
            ("Архив", FolderRole::Archive),
            ("Корзина", FolderRole::Trash),
        ],
    );
    let now = Utc::now();
    let raw = simple_raw(
        "Архивируемое письмо",
        "<arch-1@test>",
        "текст для архива",
        now.timestamp(),
    );
    backend
        .push_message(&account.id, "INBOX", raw, seen(), now)
        .expect("push");
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");
    engine.sync_account(&account.id).await.expect("sync");

    let msg = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox")
        .items[0]
        .clone();
    let op = engine
        .archive(msg.id, &msg.mailbox_id)
        .expect("archive")
        .expect("op");
    assert_eq!(op.kind, "move");
    assert_eq!(op.value.as_deref(), Some("Архив"));

    // Optimistically gone from Inbox; Archive is filled after sync (new server UID).
    assert_eq!(
        engine
            .unified_inbox(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .total,
        0
    );
    let archive = engine
        .unified_inbox(&UnifiedQuery {
            role: FolderRole::Archive,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("archive before sync");
    assert_eq!(archive.total, 0);
    assert_eq!(
        engine
            .store()
            .count_pending_ops(Some(&account.id))
            .expect("pending"),
        1
    );

    let report = engine.sync_account(&account.id).await.expect("sync");
    assert_eq!(report.pending_failed, 0);
    assert_eq!(report.pending_applied, 1);
    assert_eq!(
        engine
            .store()
            .count_pending_ops(Some(&account.id))
            .expect("pending"),
        0
    );
    assert_eq!(
        backend.mailbox_count(&account.id, "INBOX").expect("inbox"),
        0
    );
    assert_eq!(
        backend
            .mailbox_count(&account.id, "Архив")
            .expect("archive"),
        1
    );

    assert_eq!(
        engine
            .unified_inbox(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .total,
        0
    );
    let archive = engine
        .unified_inbox(&UnifiedQuery {
            role: FolderRole::Archive,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("archive after sync");
    assert_eq!(archive.total, 1);
    assert_eq!(archive.items[0].subject, "Архивируемое письмо");
    assert!(
        archive.items[0].has_body,
        "prefetched body must survive the move"
    );
    let detail = engine
        .open_message(archive.items[0].id)
        .await
        .expect("open")
        .expect("present");
    assert_eq!(detail.body_text, "текст для архива");
}

#[tokio::test]
async fn gmail_style_archive_moves_to_all_mail_without_duplicating_message() {
    let (engine, backend, _secrets) = harness();
    let account = account_for(ProviderKind::Gmail, "test@gmail.com");
    backend.insert_account(
        &account.id,
        &[
            ("INBOX", FolderRole::Inbox),
            ("Вся почта", FolderRole::All),
            ("Отправленные", FolderRole::Sent),
        ],
    );
    let now = Utc::now();
    let raw = simple_raw(
        "Письмо с метками",
        "<labels-1@test>",
        "уникальное содержимое письма",
        now.timestamp(),
    );
    backend
        .push_message(&account.id, "INBOX", raw.clone(), unseen(), now)
        .expect("push inbox");
    backend
        .push_message(&account.id, "Вся почта", raw, unseen(), now)
        .expect("push all");
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");
    engine.sync_account(&account.id).await.expect("sync");

    let inbox = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox");
    assert_eq!(inbox.total, 1);
    let all_before = engine
        .unified_inbox(&UnifiedQuery {
            role: FolderRole::All,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("all");
    assert_eq!(all_before.total, 1);
    assert_eq!(
        all_before.items[0].id, inbox.items[0].id,
        "same logical message in Inbox and All Mail"
    );

    let msg = inbox.items[0].clone();
    let op = engine
        .archive(msg.id, &msg.mailbox_id)
        .expect("archive")
        .expect("op");
    assert_eq!(op.value.as_deref(), Some("Вся почта"));
    let report = engine.sync_account(&account.id).await.expect("sync");
    assert_eq!(report.pending_failed, 0);
    assert!(report.errors.is_empty(), "errors: {:?}", report.errors);

    assert_eq!(
        engine
            .unified_inbox(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .total,
        0
    );
    assert_eq!(
        backend
            .mailbox_count(&account.id, "INBOX")
            .expect("mock inbox"),
        0
    );
    assert_eq!(
        backend
            .mailbox_count(&account.id, "Вся почта")
            .expect("mock all"),
        1
    );
    let all_after = engine
        .unified_inbox(&UnifiedQuery {
            role: FolderRole::All,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("all after");
    assert_eq!(all_after.total, 1);
    assert_eq!(all_after.items[0].subject, "Письмо с метками");
    assert!(
        all_after.items[0].has_body,
        "body fetched before the move must be kept"
    );
    let rows: i64 = engine
        .store()
        .connection()
        .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
        .expect("count messages");
    assert_eq!(rows, 1, "message must not be duplicated after archive");
    let detail = engine
        .open_message(all_after.items[0].id)
        .await
        .expect("open")
        .expect("present");
    assert!(detail.body_text.contains("уникальное содержимое"));
}

#[tokio::test]
async fn trash_then_delete_forever_removes_message_on_server() {
    let (engine, backend, _secrets) = harness();
    let account = account_for(ProviderKind::Yandex, "test@yandex.ru");
    backend.insert_account(
        &account.id,
        &[
            ("INBOX", FolderRole::Inbox),
            ("Deleted Items", FolderRole::Trash),
        ],
    );
    let now = Utc::now();
    backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw("Удаляемое", "<trash-1@test>", "удалить", now.timestamp()),
            seen(),
            now,
        )
        .expect("push");
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");
    engine.sync_account(&account.id).await.expect("sync");

    let msg = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox")
        .items[0]
        .clone();
    let op = engine
        .trash(msg.id, &msg.mailbox_id)
        .expect("trash")
        .expect("op");
    assert_eq!(op.kind, "move");
    assert_eq!(op.value.as_deref(), Some("Deleted Items"));
    engine.sync_account(&account.id).await.expect("sync");
    assert_eq!(
        backend
            .mailbox_count(&account.id, "Deleted Items")
            .expect("trash"),
        1
    );
    assert_eq!(
        engine
            .unified_inbox(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .total,
        0
    );

    // From Trash, deleting again is permanent.
    let trash_page = engine
        .unified_inbox(&UnifiedQuery {
            role: FolderRole::Trash,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("trash page");
    assert_eq!(trash_page.total, 1);
    let in_trash = trash_page.items[0].clone();
    let op = engine
        .trash(in_trash.id, &in_trash.mailbox_id)
        .expect("delete from trash")
        .expect("op");
    assert_eq!(op.kind, "delete");
    engine.sync_account(&account.id).await.expect("sync");
    assert_eq!(
        backend
            .mailbox_count(&account.id, "Deleted Items")
            .expect("trash"),
        0
    );
    assert_eq!(
        engine
            .unified_inbox(&UnifiedQuery {
                role: FolderRole::Trash,
                ..UnifiedQuery::unified_inbox()
            })
            .expect("trash")
            .total,
        0
    );
    assert_eq!(
        engine
            .store()
            .count_pending_ops(Some(&account.id))
            .expect("pending"),
        0
    );
}

#[tokio::test]
async fn lazy_body_is_fetched_on_open_and_indexed() {
    let secrets = Arc::new(MemorySecretStore::new());
    let backend = Arc::new(MockBackend::new());
    // Disable prefetch: only headers are downloaded during sync.
    let engine = Engine::new(
        Store::open_in_memory().expect("store"),
        secrets,
        backend.clone(),
    )
    .with_prefetch(0, 0);

    let account = account_for(ProviderKind::Yandex, "test@yandex.ru");
    backend.insert_account(&account.id, &[("INBOX", FolderRole::Inbox)]);
    let now = Utc::now();
    let raw = raw_email(&RawEmailSpec {
        from_name: "Пётр Иванов",
        from_email: "petr@example.org",
        to_name: "Тестовый Аккаунт",
        to_email: "test@yandex.ru",
        subject: "Большое письмо с вложением",
        date_epoch: now.timestamp(),
        text: "Полный текст с редким словом Аргентина и вложением.",
        html: None,
        attachment: Some(("данные.txt", "text/plain", b"attachment payload")),
        message_id: "<lazy-1@test>",
        in_reply_to: None,
        references: &[],
    });
    backend
        .push_message(&account.id, "INBOX", raw, unseen(), now)
        .expect("push");
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");

    let report = engine.sync_account(&account.id).await.expect("sync");
    assert_eq!(report.new_messages, 1);
    let page = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox");
    assert_eq!(page.total, 1);
    let summary = page.items[0].clone();
    assert_eq!(summary.subject, "Большое письмо с вложением");
    assert!(
        !summary.has_body,
        "body must not be downloaded when prefetch is disabled"
    );
    assert!(summary.snippet.is_empty());
    assert!(summary.from.name.as_deref() == Some("Пётр Иванов"));

    // Body words are not searchable yet.
    let before = engine
        .unified_inbox(&UnifiedQuery {
            search: Some("аргентина".into()),
            ..UnifiedQuery::unified_inbox()
        })
        .expect("search before");
    assert_eq!(before.total, 0);

    // Opening downloads the body through BODY.PEEK[] and indexes it.
    let detail = engine
        .open_message(summary.id)
        .await
        .expect("open")
        .expect("present");
    assert!(detail.has_body);
    assert!(detail.body_text.contains("Аргентина"));
    assert_eq!(detail.attachments.len(), 1);
    assert_eq!(detail.attachments[0].filename, "данные.txt");
    assert!(
        engine
            .store()
            .get_attachment_data(detail.attachments[0].id)
            .expect("attachment")
            .is_some()
    );
    assert!(detail.summary.snippet.contains("Аргентина"));

    let after = engine
        .unified_inbox(&UnifiedQuery {
            search: Some("аргентина".into()),
            ..UnifiedQuery::unified_inbox()
        })
        .expect("search after");
    assert_eq!(after.total, 1);

    // Opening again uses the local cache (even if the server drops the message body fetch).
    backend.set_offline(true);
    let cached = engine
        .open_message(summary.id)
        .await
        .expect("cached open")
        .expect("present");
    assert_eq!(cached.body_text, detail.body_text);
}

#[tokio::test]
async fn uidvalidity_change_resets_cache_and_drops_stale_ops() {
    let (engine, backend, _secrets) = harness();
    let account = account_for(ProviderKind::Yandex, "test@yandex.ru");
    backend.insert_account(
        &account.id,
        &[("INBOX", FolderRole::Inbox), ("Архив", FolderRole::Archive)],
    );
    let now = Utc::now();
    backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw("Старое письмо", "<old-1@test>", "старое", now.timestamp()),
            seen(),
            now,
        )
        .expect("push");
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");
    engine.sync_account(&account.id).await.expect("sync");
    let old = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox")
        .items[0]
        .clone();
    let old_uidvalidity = old.uidvalidity;
    // User stars the old message while offline; the operation is queued against the old validity.
    engine
        .mark_flagged(old.id, &old.mailbox_id, true)
        .expect("flag");
    assert_eq!(
        engine
            .store()
            .count_pending_ops(Some(&account.id))
            .expect("pending"),
        1
    );

    // Server rebuilds the mailbox: UIDVALIDITY changes, old message disappears, a new one arrives.
    assert!(backend.reset_mailbox(&account.id, "INBOX", old_uidvalidity + 7));
    let new_uid = backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw(
                "Новое письмо",
                "<new-1@test>",
                "новое тело",
                now.timestamp() + 60,
            ),
            unseen(),
            now + Duration::seconds(60),
        )
        .expect("push new");
    assert_eq!(new_uid, 1, "UIDs restart after rebuild");

    let report = engine
        .sync_account(&account.id)
        .await
        .expect("sync after reset");
    assert_eq!(report.pending_failed, 0);
    assert_eq!(report.new_messages, 1);
    assert_eq!(
        engine
            .store()
            .count_pending_ops(Some(&account.id))
            .expect("pending"),
        0,
        "stale op must be dropped"
    );
    let page = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox");
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].subject, "Новое письмо");
    assert_eq!(page.items[0].uidvalidity, old_uidvalidity + 7);
    assert_eq!(page.items[0].uid, 1);
    // Archive was not touched by the reset: INBOX is index 0 (8100), Archive index 1 (8101).
    let archive = engine
        .store()
        .find_mailbox_by_role(&account.id, FolderRole::Archive)
        .expect("archive")
        .expect("exists");
    assert_eq!(
        archive.uidvalidity,
        Some(8101),
        "untouched mailbox keeps its validity"
    );
}

#[tokio::test]
async fn offline_sync_fails_actions_queue_and_outbox_flushes_when_online() {
    let (engine, backend, _secrets) = harness();
    let account = account_for(ProviderKind::Yandex, "test@yandex.ru");
    backend.insert_account(
        &account.id,
        &[
            ("INBOX", FolderRole::Inbox),
            ("Отправленные", FolderRole::Sent),
            ("Архив", FolderRole::Archive),
        ],
    );
    let now = Utc::now();
    let uid = backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw("До офлайна", "<online-1@test>", "текст", now.timestamp()),
            unseen(),
            now,
        )
        .expect("push");
    engine
        .add_account(&account, &Secret::new("app-password"))
        .expect("add");
    engine
        .sync_account(&account.id)
        .await
        .expect("initial sync");
    let msg = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox")
        .items[0]
        .clone();

    // Go offline.
    backend.set_offline(true);
    let err = engine
        .sync_account(&account.id)
        .await
        .expect_err("sync while offline must fail");
    assert!(
        matches!(err, SyncError::Network(_)),
        "unexpected error: {err:?}"
    );
    assert!(err.is_transient());

    // Local action works offline and stays queued.
    engine
        .mark_seen(msg.id, &msg.mailbox_id, true)
        .expect("mark seen offline");
    assert!(
        engine
            .unified_inbox(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .items[0]
            .flags
            .seen
    );
    assert_eq!(
        engine
            .store()
            .count_pending_ops(Some(&account.id))
            .expect("pending"),
        1
    );

    // Sending while offline queues the message in the outbox.
    let draft = SendDraft {
        to: vec![Address::new(Some("Анна"), "anna@example.org")],
        cc: vec![],
        bcc: vec![Address::new(None::<String>, "hidden@example.org")],
        subject: "Письмо из офлайна".into(),
        body_text: "Текст письма, написанного без сети.".into(),
        body_html: None,
        attachments: vec![OutgoingAttachment {
            filename: "файл.txt".into(),
            mime: "text/plain".into(),
            data: b"offline attachment".to_vec(),
        }],
        in_reply_to: None,
        references: vec![],
    };
    let receipt = engine
        .send(&account.id, draft.clone())
        .await
        .expect("queued send");
    assert!(receipt.queued);
    assert!(receipt.accepted.is_empty());
    assert!(receipt.message_id_header.ends_with("@yandex.ru>"));
    let outbox = engine.outbox(Some(&account.id)).expect("outbox");
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].subject, "Письмо из офлайна");
    assert_eq!(outbox[0].to_addrs, vec!["anna@example.org".to_string()]);
    assert_eq!(outbox[0].bcc_addrs, vec!["hidden@example.org".to_string()]);
    assert_eq!(outbox[0].status, "queued");

    // Flushing while still offline records a failed attempt but keeps the message.
    let flush = engine
        .flush_outbox(Some(&account.id))
        .await
        .expect("flush offline");
    assert_eq!((flush.sent, flush.failed, flush.remaining), (0, 1, 1));
    let outbox = engine.outbox(Some(&account.id)).expect("outbox");
    assert_eq!(outbox[0].attempts, 1);
    assert!(outbox[0].last_error.is_some());

    // Back online: queued flag is replayed, outbox is delivered, Sent copy appears.
    backend.set_offline(false);
    let report = engine.sync_account(&account.id).await.expect("sync online");
    assert_eq!(report.pending_failed, 0);
    assert!(report.pending_applied >= 1);
    assert_eq!(
        engine
            .store()
            .count_pending_ops(Some(&account.id))
            .expect("pending"),
        0
    );
    assert!(
        backend
            .message_flags(&account.id, "INBOX", uid)
            .expect("flags")
            .seen
    );

    let flush = engine
        .flush_outbox(Some(&account.id))
        .await
        .expect("flush online");
    assert_eq!((flush.sent, flush.failed, flush.remaining), (1, 0, 0));
    assert!(engine.outbox(Some(&account.id)).expect("outbox").is_empty());
    assert_eq!(
        backend
            .mailbox_count(&account.id, "Отправленные")
            .expect("sent"),
        1
    );

    engine.sync_account(&account.id).await.expect("sync sent");
    let sent = engine
        .unified_inbox(&UnifiedQuery {
            role: FolderRole::Sent,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("sent folder");
    assert_eq!(sent.total, 1);
    assert_eq!(sent.items[0].subject, "Письмо из офлайна");
    let sent_detail = engine
        .open_message(sent.items[0].id)
        .await
        .expect("open sent")
        .expect("present");
    assert!(sent_detail.body_text.contains("без сети"));
    // Bcc recipients are part of the SMTP envelope and the outbox metadata (asserted above),
    // but are deliberately never written into the transmitted MIME or its Sent copy.
    assert!(
        sent_detail.bcc.is_empty(),
        "Bcc header must not leak into the sent copy"
    );

    // Online send goes out immediately and is not queued.
    let receipt = engine.send(&account.id, draft).await.expect("online send");
    assert!(!receipt.queued);
    assert_eq!(
        receipt.accepted,
        vec![
            "anna@example.org".to_string(),
            "hidden@example.org".to_string()
        ]
    );
    assert!(engine.outbox(None).expect("outbox").is_empty());
    assert_eq!(
        backend
            .mailbox_count(&account.id, "Отправленные")
            .expect("sent"),
        2
    );
}

#[tokio::test]
async fn permanent_send_failure_is_reported_and_not_queued() {
    let (engine, backend, _secrets) = harness();
    let account = account_for(ProviderKind::Yandex, "test@yandex.ru");
    backend.insert_account(
        &account.id,
        &[
            ("INBOX", FolderRole::Inbox),
            ("Отправленные", FolderRole::Sent),
        ],
    );
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");
    engine.sync_account(&account.id).await.expect("sync");

    backend.fail_next_send("550 5.1.1 mailbox unavailable");
    let draft = SendDraft {
        to: vec![Address::new(None::<String>, "ghost@example.org")],
        subject: "Не дойдёт".into(),
        body_text: "Текст".into(),
        ..Default::default()
    };
    let err = engine
        .send(&account.id, draft.clone())
        .await
        .expect_err("must fail");
    assert!(
        matches!(err, SyncError::Backend(_)),
        "unexpected error: {err:?}"
    );
    assert!(!err.is_transient());
    assert!(
        engine.outbox(None).expect("outbox").is_empty(),
        "permanent failures are not queued"
    );

    // Invalid input (no recipients / header injection) is rejected before contacting the server.
    let no_recipients = SendDraft {
        to: vec![],
        subject: "x".into(),
        body_text: "y".into(),
        ..Default::default()
    };
    assert!(engine.send(&account.id, no_recipients).await.is_err());
    let injected = SendDraft {
        to: vec![Address::new(None::<String>, "a@example.org")],
        subject: "x\r\nBcc: evil@example.org".into(),
        body_text: "y".into(),
        ..Default::default()
    };
    assert!(engine.send(&account.id, injected).await.is_err());
    assert!(engine.outbox(None).expect("outbox").is_empty());
}

#[tokio::test]
async fn sync_pulls_new_mail_flag_changes_and_server_removals() {
    let (engine, backend, _secrets) = harness();
    let account = account_for(ProviderKind::Yandex, "test@yandex.ru");
    backend.insert_account(
        &account.id,
        &[("INBOX", FolderRole::Inbox), ("Архив", FolderRole::Archive)],
    );
    let now = Utc::now();
    let uid1 = backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw("Первое", "<s1@test>", "один", now.timestamp() - 100),
            seen(),
            now - Duration::seconds(100),
        )
        .expect("push1");
    let uid2 = backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw("Второе", "<s2@test>", "два", now.timestamp() - 50),
            seen(),
            now - Duration::seconds(50),
        )
        .expect("push2");
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");
    let first = engine.sync_account(&account.id).await.expect("first sync");
    assert_eq!(first.new_messages, 2);
    assert_eq!(first.mailboxes_synced, 2);

    // Nothing changed: second sync downloads nothing.
    let second = engine.sync_account(&account.id).await.expect("second sync");
    assert_eq!(second.new_messages, 0);
    assert_eq!(second.removed_messages, 0);

    // New message arrives, one old message is removed, another is flagged by another client.
    backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw("Третье", "<s3@test>", "три", now.timestamp()),
            unseen(),
            now,
        )
        .expect("push3");
    assert!(backend.remove_message(&account.id, "INBOX", uid1));
    backend.set_flags(
        &account.id,
        "INBOX",
        uid2,
        MessageFlags {
            flagged: true,
            ..seen()
        },
    );

    let third = engine.sync_account(&account.id).await.expect("third sync");
    assert_eq!(third.new_messages, 1);
    assert_eq!(third.removed_messages, 1);
    assert!(third.flags_updated >= 1);
    let inbox = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox");
    assert_eq!(inbox.total, 2);
    assert_eq!(inbox.items[0].subject, "Третье");
    assert!(!inbox.items[0].flags.seen);
    assert_eq!(inbox.items[1].subject, "Второе");
    assert!(inbox.items[1].flags.flagged);

    // Searching for the removed message no longer matches.
    let gone = engine
        .unified_inbox(&UnifiedQuery {
            search: Some("один".into()),
            ..UnifiedQuery::unified_inbox()
        })
        .expect("search");
    assert_eq!(gone.total, 0);
}

#[tokio::test]
async fn failed_operation_stays_queued_and_sync_reports_it() {
    let (engine, backend, _secrets) = harness();
    let account = account_for(ProviderKind::Yandex, "test@yandex.ru");
    backend.insert_account(&account.id, &[("INBOX", FolderRole::Inbox)]);
    let now = Utc::now();
    let uid = backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw("Письмо", "<fail-1@test>", "текст", now.timestamp()),
            unseen(),
            now,
        )
        .expect("push");
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");
    engine.sync_account(&account.id).await.expect("sync");
    let msg = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox")
        .items[0]
        .clone();

    backend.set_fail_flag_ops(true);
    engine
        .mark_seen(msg.id, &msg.mailbox_id, true)
        .expect("mark");
    let report = engine
        .sync_account(&account.id)
        .await
        .expect("sync with failure");
    assert_eq!(report.pending_failed, 1);
    assert_eq!(report.pending_applied, 0);
    assert!(
        report.errors.iter().any(|e| e.contains("seen")),
        "errors: {:?}",
        report.errors
    );
    assert_eq!(
        engine
            .store()
            .count_pending_ops(Some(&account.id))
            .expect("pending"),
        1,
        "operation must stay queued"
    );
    assert!(
        !backend
            .message_flags(&account.id, "INBOX", uid)
            .expect("flags")
            .seen
    );
    // Local state stays optimistic.
    assert!(
        engine
            .unified_inbox(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .items[0]
            .flags
            .seen
    );

    // Once the server recovers the same queued operation is applied.
    backend.set_fail_flag_ops(false);
    let report = engine
        .sync_account(&account.id)
        .await
        .expect("sync recovered");
    assert_eq!(report.pending_failed, 0);
    assert_eq!(report.pending_applied, 1);
    assert_eq!(
        engine
            .store()
            .count_pending_ops(Some(&account.id))
            .expect("pending"),
        0
    );
    assert!(
        backend
            .message_flags(&account.id, "INBOX", uid)
            .expect("flags")
            .seen
    );
}

#[tokio::test]
async fn removing_account_clears_store_and_secret() {
    let (engine, backend, secrets) = harness();
    let account = account_for(ProviderKind::Gmail, "test@gmail.com");
    backend.insert_account(&account.id, &[("INBOX", FolderRole::Inbox)]);
    let now = Utc::now();
    backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw("Письмо", "<rm-1@test>", "текст", now.timestamp()),
            seen(),
            now,
        )
        .expect("push");
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");
    engine.sync_account(&account.id).await.expect("sync");
    assert_eq!(engine.list_accounts().expect("accounts").len(), 1);
    assert!(
        secrets
            .get(&account_secret_key(&account.id))
            .expect("secret")
            .is_some()
    );

    assert!(engine.remove_account(&account.id).expect("remove"));
    assert!(engine.list_accounts().expect("accounts").is_empty());
    assert!(
        secrets
            .get(&account_secret_key(&account.id))
            .expect("secret")
            .is_none()
    );
    assert_eq!(
        engine
            .unified_inbox(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .total,
        0
    );
    let fts: i64 = engine
        .store()
        .connection()
        .query_row("SELECT COUNT(*) FROM message_fts", [], |r| r.get(0))
        .expect("fts");
    assert_eq!(fts, 0);
    assert!(
        engine.sync_account(&account.id).await.is_err(),
        "removed account cannot be synced"
    );
}

#[tokio::test]
async fn account_without_backend_registration_reports_clear_error() {
    let (engine, _backend, _secrets) = harness();
    let account = account_for(ProviderKind::VkMail, "test@mail.ru");
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");
    let err = engine
        .sync_account(&account.id)
        .await
        .expect_err("unregistered");
    assert!(
        matches!(err, SyncError::NotFound(_)),
        "unexpected error: {err:?}"
    );
}

#[tokio::test]
async fn header_cached_message_keeps_body_when_flags_change_later() {
    // Prefetch disabled: the message is stored header-only, then opened, then flagged.
    let secrets = Arc::new(MemorySecretStore::new());
    let backend = Arc::new(MockBackend::new());
    let engine = Engine::new(
        Store::open_in_memory().expect("store"),
        secrets,
        backend.clone(),
    )
    .with_prefetch(0, 4096);
    let account = account_for(ProviderKind::Yandex, "test@yandex.ru");
    backend.insert_account(
        &account.id,
        &[("INBOX", FolderRole::Inbox), ("Архив", FolderRole::Archive)],
    );
    let now = Utc::now();
    let raw = simple_raw(
        "Смешанное письмо",
        "<mix-1@test>",
        "тело для проверки слияния",
        now.timestamp(),
    );
    backend
        .push_message(&account.id, "INBOX", raw, unseen(), now)
        .expect("push");
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");
    engine.sync_account(&account.id).await.expect("sync");
    let msg = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox")
        .items[0]
        .clone();
    assert!(!msg.has_body);

    // An unrelated new message arrives and the cached one gets a body; after sync the body stays.
    let detail = engine
        .open_message(msg.id)
        .await
        .expect("open")
        .expect("present");
    assert!(detail.has_body);
    backend.set_flags(
        &account.id,
        "INBOX",
        msg.uid,
        MessageFlags {
            flagged: true,
            ..seen()
        },
    );
    backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw("Ещё письмо", "<mix-2@test>", "второе", now.timestamp() + 5),
            unseen(),
            now + Duration::seconds(5),
        )
        .expect("push2");
    let report = engine.sync_account(&account.id).await.expect("second sync");
    assert_eq!(report.new_messages, 1, "only the new message is downloaded");
    let page = engine
        .unified_inbox(&UnifiedQuery {
            collapse_threads: false,
            limit: 10,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("flat");
    assert_eq!(page.total, 2);
    let old = page
        .items
        .iter()
        .find(|m| m.uid == msg.uid)
        .expect("old message");
    assert!(old.has_body, "cached body must survive flag updates");
    assert!(old.flags.flagged);
    assert!(
        old.flags.seen,
        "server flags changed by another client are pulled"
    );
    let reopened = engine
        .open_message(msg.id)
        .await
        .expect("reopen")
        .expect("present");
    assert!(reopened.body_text.contains("слияния"));
}

#[tokio::test]
async fn arrival_notices_cover_only_fresh_unread_inbox_mail() {
    let (engine, backend, _secrets) = harness();
    let account = account_for(ProviderKind::Yandex, "test@yandex.ru");
    backend.insert_account(
        &account.id,
        &[
            ("INBOX", FolderRole::Inbox),
            ("Отправленные", FolderRole::Sent),
            ("Черновики", FolderRole::Drafts),
            ("Спам", FolderRole::Junk),
        ],
    );
    let now = Utc::now();
    backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw(
                "Первое письмо",
                "<arrival-1@test>",
                "Привет из теста",
                now.timestamp(),
            ),
            unseen(),
            now,
        )
        .expect("push");
    engine
        .add_account(&account, &Secret::new("pw"))
        .expect("add");

    // The first pull inserts the message, so the shell can raise a notification for it.
    let first = engine.sync_account(&account.id).await.expect("first sync");
    assert_eq!(first.new_messages, 1);
    assert_eq!(first.new_arrivals.len(), 1);
    let notice = &first.new_arrivals[0];
    let inbox = engine
        .unified_inbox(&UnifiedQuery::unified_inbox())
        .expect("inbox");
    assert_eq!(notice.message_id, inbox.items[0].id);
    assert_eq!(notice.account_id, account.id);
    assert_eq!(notice.account_email, "test@yandex.ru");
    assert_eq!(notice.from_name, "Анна Соколова");
    assert_eq!(notice.from_email, "anna@example.org");
    assert_eq!(notice.subject, "Первое письмо");
    assert!(notice.snippet.contains("Привет из теста"));
    assert!(!notice.has_attachments);

    // Nothing new on the next pass: no repeated notification.
    let second = engine.sync_account(&account.id).await.expect("second sync");
    assert_eq!(second.new_messages, 0);
    assert!(second.new_arrivals.is_empty());

    // Only fresh unread non-draft INBOX messages notify: read, draft, sent and junk are skipped.
    backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw(
                "Уже прочитано",
                "<arrival-2@test>",
                "текст",
                now.timestamp(),
            ),
            seen(),
            now,
        )
        .expect("push seen");
    let draft = MessageFlags {
        draft: true,
        ..unseen()
    };
    backend
        .push_message(
            &account.id,
            "INBOX",
            simple_raw("Черновик", "<arrival-3@test>", "текст", now.timestamp()),
            draft,
            now,
        )
        .expect("push draft");
    backend
        .push_message(
            &account.id,
            "Отправленные",
            simple_raw("Отправленное", "<arrival-4@test>", "текст", now.timestamp()),
            unseen(),
            now,
        )
        .expect("push sent");
    backend
        .push_message(
            &account.id,
            "Спам",
            simple_raw("Спам", "<arrival-5@test>", "текст", now.timestamp()),
            unseen(),
            now,
        )
        .expect("push spam");
    let notice_mail = raw_email(&RawEmailSpec {
        from_name: "",
        from_email: "robot@example.org",
        to_name: "Тестовый Аккаунт",
        to_email: "test@yandex.ru",
        subject: "",
        date_epoch: now.timestamp(),
        text: "Краткий текст для уведомления",
        html: None,
        attachment: Some(("report.txt", "text/plain", b"data")),
        message_id: "<arrival-6@test>",
        in_reply_to: None,
        references: &[],
    });
    backend
        .push_message(&account.id, "INBOX", notice_mail, unseen(), now)
        .expect("push unread");
    let third = engine.sync_account(&account.id).await.expect("third sync");
    assert_eq!(third.new_messages, 5);
    assert_eq!(third.new_arrivals.len(), 1);
    let only = &third.new_arrivals[0];
    assert_eq!(only.subject, "Без темы");
    assert_eq!(only.from_name, "robot@example.org");
    assert_eq!(only.from_email, "robot@example.org");
    assert!(only.has_attachments);
    assert!(only.snippet.contains("Краткий текст"));
}
