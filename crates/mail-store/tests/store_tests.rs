use chrono::{DateTime, TimeZone, Utc};
use sha2::{Digest, Sha256};
use wbs_mail_domain::{
    Account, Address, AuthKind, ConnectionSecurity, FolderRole, IncomingMessage, MessageFlags,
    ParsedAttachment, ParsedMessage, ProviderKind, ServerConfig, UnifiedQuery,
};
use wbs_mail_store::{FlagChange, Store, StoreError};

fn dt(epoch: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(epoch, 0).single().expect("valid epoch")
}

fn account(id: &str, provider: ProviderKind, email: &str, color: &str) -> Account {
    Account {
        id: id.into(),
        email: email.into(),
        display_name: format!("Аккаунт {id}"),
        provider,
        color: color.into(),
        imap: ServerConfig::new("imap.example.org", 993, ConnectionSecurity::Tls),
        smtp: ServerConfig::new("smtp.example.org", 465, ConnectionSecurity::Tls),
        username: email.into(),
        smtp_username: None,
        auth_kind: AuthKind::AppPassword,
        created_at: dt(1_700_000_000 + id.len() as i64),
    }
}

fn sha(input: &str) -> String {
    let mut h = Sha256::new();
    h.update(input.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[allow(clippy::too_many_arguments)]
fn incoming(
    uid: u32,
    uidvalidity: u32,
    subject: &str,
    from_name: &str,
    from_email: &str,
    date_epoch: i64,
    body: Option<&str>,
    flags: MessageFlags,
    message_id: Option<&str>,
    in_reply_to: Option<&str>,
    references: &[&str],
) -> IncomingMessage {
    let parsed = ParsedMessage {
        message_id: message_id.map(Into::into),
        in_reply_to: in_reply_to.map(Into::into),
        references: references.iter().map(|s| (*s).into()).collect(),
        subject: subject.into(),
        from: Some(Address::new(Some(from_name), from_email)),
        to: vec![Address::new(None::<String>, "me@example.org")],
        cc: vec![],
        bcc: vec![],
        reply_to: None,
        date: Some(dt(date_epoch)),
        body_text: body.map(Into::into),
        body_html: None,
        snippet: body
            .map(|b| b.chars().take(80).collect())
            .unwrap_or_default(),
        has_attachments: false,
        attachments: vec![],
        raw_size: body.map(|b| b.len() as u64).unwrap_or(0),
        raw_sha256: sha(&format!("{subject}-{uid}-{date_epoch}")),
    };
    IncomingMessage {
        parsed,
        uid,
        uidvalidity,
        flags,
        size_bytes: body.map(|b| b.len() as u32).unwrap_or(0),
        internal_date: Some(dt(date_epoch)),
        modseq: None,
        has_body: body.is_some(),
    }
}

fn seed_account(store: &Store, id: &str, provider: ProviderKind, email: &str) {
    store
        .upsert_account(&account(id, provider, email, "#8b5cf6"))
        .expect("account");
}

#[test]
fn schema_fts_and_account_round_trip() {
    let store = Store::open_in_memory().expect("open");
    assert_eq!(store.schema_version().expect("version"), 1);
    // FTS5 must be compiled in.
    let fts_count: i64 = store
        .connection()
        .query_row("SELECT COUNT(*) FROM message_fts", [], |r| r.get(0))
        .expect("fts5 available");
    assert_eq!(fts_count, 0);

    let acc = account("acc1", ProviderKind::Gmail, "me@gmail.com", "#ff6b5b");
    store.upsert_account(&acc).expect("insert");
    assert_eq!(store.get_account("acc1").expect("get"), Some(acc.clone()));
    assert_eq!(store.list_accounts().expect("list"), vec![acc]);
}

#[test]
fn unified_inbox_sorted_filtered_and_paginated() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
    seed_account(&store, "b", ProviderKind::Yandex, "b@yandex.ru");
    let inbox_a = store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("mailbox");
    let inbox_b = store
        .upsert_mailbox("b", "INBOX", FolderRole::Inbox)
        .expect("mailbox");

    let m1 = incoming(
        1,
        10,
        "Старое письмо",
        "Анна",
        "anna@example.org",
        100,
        Some("текст один"),
        MessageFlags::default(),
        Some("<m1@x>"),
        None,
        &[],
    );
    let m2 = incoming(
        2,
        10,
        "Новое письмо Gmail",
        "Иван",
        "ivan@example.org",
        300,
        Some("текст два"),
        MessageFlags {
            seen: true,
            flagged: true,
            ..Default::default()
        },
        Some("<m2@x>"),
        None,
        &[],
    );
    let m3 = incoming(
        1,
        20,
        "Свежее письмо Яндекс",
        "Ольга",
        "olga@example.org",
        200,
        Some("текст три"),
        MessageFlags {
            seen: true,
            ..Default::default()
        },
        Some("<m3@x>"),
        None,
        &[],
    );
    store
        .upsert_incoming_batch("a", &inbox_a.id, &[m1, m2])
        .expect("insert a");
    store
        .upsert_incoming_batch("b", &inbox_b.id, &[m3])
        .expect("insert b");
    store.refresh_mailbox_counts(&inbox_a.id).expect("counts");

    let q = UnifiedQuery {
        limit: 2,
        ..UnifiedQuery::unified_inbox()
    };
    let page1 = store.list_messages(&q).expect("page1");
    assert_eq!(page1.total, 3);
    assert_eq!(page1.items.len(), 2);
    assert_eq!(page1.items[0].subject, "Новое письмо Gmail");
    assert_eq!(page1.items[1].subject, "Свежее письмо Яндекс");
    assert!(page1.next_cursor.is_some());
    let cursor = page1.next_cursor.clone();
    let page2 = store
        .list_messages(&UnifiedQuery {
            cursor,
            limit: 2,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("page2");
    assert_eq!(page2.items.len(), 1);
    assert_eq!(page2.items[0].subject, "Старое письмо");
    assert!(page2.next_cursor.is_none());

    let only_a = store
        .list_messages(&UnifiedQuery {
            account_ids: vec!["a".into()],
            ..UnifiedQuery::unified_inbox()
        })
        .expect("only a");
    assert_eq!(only_a.total, 2);
    assert!(only_a.items.iter().all(|m| m.account_id == "a"));

    let unread = store
        .list_messages(&UnifiedQuery {
            unread_only: true,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("unread");
    assert_eq!(unread.items.len(), 1);
    assert_eq!(unread.items[0].subject, "Старое письмо");

    let flagged = store
        .list_messages(&UnifiedQuery {
            flagged_only: true,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("flagged");
    assert_eq!(flagged.items.len(), 1);
    assert_eq!(flagged.items[0].subject, "Новое письмо Gmail");

    let none = store
        .list_messages(&UnifiedQuery {
            has_attachments_only: true,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("attachments");
    assert_eq!(none.items.len(), 0);
}

#[test]
fn overview_counts_inbox_per_account() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
    let inbox = store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("mailbox");
    let archive = store
        .upsert_mailbox("a", "Archive", FolderRole::Archive)
        .expect("mailbox");
    store
        .upsert_incoming_batch(
            "a",
            &inbox.id,
            &[
                incoming(
                    1,
                    1,
                    "one",
                    "A",
                    "a@x",
                    10,
                    Some("b"),
                    MessageFlags::default(),
                    Some("<1@x>"),
                    None,
                    &[],
                ),
                incoming(
                    2,
                    1,
                    "two",
                    "A",
                    "a@x",
                    20,
                    Some("b"),
                    MessageFlags {
                        seen: true,
                        ..Default::default()
                    },
                    Some("<2@x>"),
                    None,
                    &[],
                ),
            ],
        )
        .expect("insert");
    store
        .upsert_incoming_batch(
            "a",
            &archive.id,
            &[incoming(
                1,
                2,
                "arch",
                "A",
                "a@x",
                30,
                Some("b"),
                MessageFlags {
                    seen: true,
                    ..Default::default()
                },
                Some("<3@x>"),
                None,
                &[],
            )],
        )
        .expect("insert archive");
    let overview = store.list_account_overviews().expect("overview");
    assert_eq!(overview.len(), 1);
    assert_eq!(overview[0].unread, 1);
    assert_eq!(overview[0].total, 2);
}

#[test]
fn threads_collapse_and_report_counts() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
    let inbox = store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("mailbox");
    let root = incoming(
        1,
        1,
        "Проект Альфа",
        "Пётр",
        "p@x",
        100,
        Some("начало"),
        MessageFlags::default(),
        Some("<root@x>"),
        None,
        &[],
    );
    let reply = incoming(
        2,
        1,
        "Re: Проект Альфа",
        "Пётр",
        "p@x",
        200,
        Some("ответ"),
        MessageFlags {
            seen: true,
            ..Default::default()
        },
        Some("<reply@x>"),
        Some("<root@x>"),
        &["<root@x>"],
    );
    let other = incoming(
        3,
        1,
        "Другое",
        "Мария",
        "m@x",
        150,
        Some("другое"),
        MessageFlags {
            seen: true,
            ..Default::default()
        },
        Some("<other@x>"),
        None,
        &[],
    );
    store
        .upsert_incoming_batch("a", &inbox.id, &[root, reply, other])
        .expect("insert");

    let grouped = store
        .list_messages(&UnifiedQuery::unified_inbox())
        .expect("grouped");
    assert_eq!(grouped.total, 2);
    assert_eq!(grouped.items.len(), 2);
    let conv = &grouped.items[0];
    assert_eq!(conv.subject, "Re: Проект Альфа");
    assert_eq!(conv.thread_count, 2);
    assert_eq!(conv.thread_unread, 1);
    assert_eq!(grouped.items[1].subject, "Другое");

    let flat = store
        .list_messages(&UnifiedQuery {
            collapse_threads: false,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("flat");
    assert_eq!(flat.total, 3);
    assert_eq!(flat.items.len(), 3);
    assert!(flat.items.iter().all(|m| m.thread_count == 1));
}

#[test]
fn search_covers_subject_body_sender_and_cyrillic_prefix() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Yandex, "a@yandex.ru");
    let inbox = store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("mailbox");
    let m1 = incoming(
        1,
        1,
        "Отчёт за квартал",
        "Иванов Пётр",
        "petr@x",
        100,
        Some("Квартальный отчёт по проекту Альфа готов"),
        MessageFlags::default(),
        Some("<r1@x>"),
        None,
        &[],
    );
    let m2 = incoming(
        2,
        1,
        "Привет",
        "Мария",
        "maria@x",
        200,
        Some("совсем другой текст"),
        MessageFlags::default(),
        Some("<r2@x>"),
        None,
        &[],
    );
    store
        .upsert_incoming_batch("a", &inbox.id, &[m1, m2])
        .expect("insert");

    for term in ["отч", "Альфа", "иванов", "квартал"] {
        let res = store
            .list_messages(&UnifiedQuery {
                search: Some(term.into()),
                ..UnifiedQuery::unified_inbox()
            })
            .expect("search");
        assert_eq!(res.total, 1, "term {term}");
        assert_eq!(res.items[0].subject, "Отчёт за квартал");
    }
    let none = store
        .list_messages(&UnifiedQuery {
            search: Some("несуществующее".into()),
            ..UnifiedQuery::unified_inbox()
        })
        .expect("search");
    assert_eq!(none.total, 0);
    // Quoting/operators in user input must not break FTS or inject syntax.
    let tricky = store
        .list_messages(&UnifiedQuery {
            search: Some("\" OR 1=1 --".into()),
            ..UnifiedQuery::unified_inbox()
        })
        .expect("tricky search");
    assert_eq!(tricky.total, 0);
}

#[test]
fn header_only_then_body_update_merges_and_indexes_attachment() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
    let inbox = store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("mailbox");
    let header = incoming(
        7,
        1,
        "Большое письмо",
        "Сергей",
        "s@x",
        100,
        None,
        MessageFlags::default(),
        Some("<big@x>"),
        None,
        &[],
    );
    let out = store
        .upsert_incoming_batch("a", &inbox.id, &[header])
        .expect("insert header");
    let id = out[0].message_id;
    assert!(out[0].inserted);

    let detail = store
        .get_message_detail(id, None)
        .expect("detail")
        .expect("present");
    assert!(!detail.has_body);
    assert!(detail.body_text.is_empty());
    assert!(!detail.summary.has_body);

    store
        .update_message_body(
            id,
            &ParsedMessage {
                body_text: Some("Полный текст с вложением и словом Аргентина".into()),
                body_html: Some("<p>Полный текст</p>".into()),
                snippet: "Полный текст с вложением".into(),
                has_attachments: true,
                attachments: vec![ParsedAttachment {
                    filename: "doc.pdf".into(),
                    mime: "application/pdf".into(),
                    size_bytes: 4,
                    content_id: None,
                    is_inline: false,
                    data: Some(vec![1, 2, 3, 4]),
                }],
                ..Default::default()
            },
        )
        .expect("update body");

    let detail = store
        .get_message_detail(id, None)
        .expect("detail")
        .expect("present");
    assert!(detail.has_body);
    assert!(detail.body_text.contains("Аргентина"));
    assert_eq!(detail.body_html.as_deref(), Some("<p>Полный текст</p>"));
    assert_eq!(detail.attachments.len(), 1);
    assert_eq!(detail.attachments[0].filename, "doc.pdf");
    assert!(detail.summary.has_attachments);
    let found = store
        .list_messages(&UnifiedQuery {
            search: Some("аргент".into()),
            ..UnifiedQuery::unified_inbox()
        })
        .expect("search after body");
    assert_eq!(found.total, 1);
    let attachments_count: i64 = store
        .connection()
        .query_row("SELECT COUNT(*) FROM attachments", [], |r| r.get(0))
        .expect("attachments");
    assert_eq!(attachments_count, 1);
}

#[test]
fn flags_update_locally_queue_ops_and_refresh_counts() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
    let inbox = store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("mailbox");
    let out = store
        .upsert_incoming_batch(
            "a",
            &inbox.id,
            &[incoming(
                5,
                9,
                "Письмо",
                "А",
                "a@x",
                100,
                Some("текст"),
                MessageFlags::default(),
                Some("<f@x>"),
                None,
                &[],
            )],
        )
        .expect("insert");
    let id = out[0].message_id;

    let op = store
        .set_flag_local(id, &inbox.id, FlagChange::Seen, true)
        .expect("seen")
        .expect("op");
    assert_eq!(op.kind, "seen");
    assert_eq!(op.value.as_deref(), Some("1"));
    assert_eq!(op.uid, 5);
    assert_eq!(op.uidvalidity, 9);
    assert_eq!(store.list_account_overviews().expect("ov")[0].unread, 0);
    let pending = store.list_pending_ops("a").expect("pending");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].mailbox_name, "INBOX");

    let page = store
        .list_messages(&UnifiedQuery {
            unread_only: true,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("unread");
    assert_eq!(page.total, 0);

    assert!(store.remove_pending_op(op.id).expect("remove"));
    assert!(store.list_pending_ops("a").expect("pending").is_empty());

    // Server refresh can override local flags; counts follow.
    let changed = store
        .update_flags_from_server(&inbox.id, 9, 5, MessageFlags::default(), None)
        .expect("server");
    assert!(changed);
    assert_eq!(store.list_account_overviews().expect("ov")[0].unread, 1);

    let flag_op = store
        .set_flag_local(id, &inbox.id, FlagChange::Flagged, true)
        .expect("flag")
        .expect("op");
    assert_eq!(flag_op.kind, "flagged");
    let flagged = store
        .list_messages(&UnifiedQuery {
            flagged_only: true,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("flagged");
    assert_eq!(flagged.total, 1);
    assert!(flagged.items[0].flags.flagged);
}

#[test]
fn move_archive_removes_from_inbox_and_queues_operation() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
    let inbox = store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("inbox");
    let archive = store
        .upsert_mailbox("a", "Архив", FolderRole::Archive)
        .expect("archive");
    let out = store
        .upsert_incoming_batch(
            "a",
            &inbox.id,
            &[incoming(
                8,
                3,
                "Архивировать меня",
                "А",
                "a@x",
                100,
                Some("уникальноеслово"),
                MessageFlags::default(),
                Some("<mv@x>"),
                None,
                &[],
            )],
        )
        .expect("insert");
    let id = out[0].message_id;

    let op = store
        .move_message_local(id, &inbox.id, &archive.id)
        .expect("move")
        .expect("op");
    assert_eq!(op.kind, "move");
    assert_eq!(op.value.as_deref(), Some("Архив"));
    assert_eq!(op.uid, 8);
    assert_eq!(
        store
            .list_messages(&UnifiedQuery::unified_inbox())
            .expect("inbox")
            .total,
        0
    );
    // The local message was an orphan and must be removed from search too.
    let search = store
        .list_messages(&UnifiedQuery {
            search: Some("уникальноеслово".into()),
            ..UnifiedQuery::unified_inbox()
        })
        .expect("search");
    assert_eq!(search.total, 0);
    let ghosts: i64 = store
        .connection()
        .query_row("SELECT COUNT(*) FROM message_fts", [], |r| r.get(0))
        .expect("fts count");
    assert_eq!(ghosts, 0);

    // Next sync brings the archived copy with a server UID and it appears in Archive.
    let archived = incoming(
        1,
        4,
        "Архивировать меня",
        "А",
        "a@x",
        100,
        Some("уникальноеслово"),
        MessageFlags {
            seen: true,
            ..Default::default()
        },
        Some("<mv@x>"),
        None,
        &[],
    );
    store
        .upsert_incoming_batch("a", &archive.id, &[archived])
        .expect("sync archive");
    let archive_page = store
        .list_messages(&UnifiedQuery {
            role: FolderRole::Archive,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("archive page");
    assert_eq!(archive_page.total, 1);
    assert_eq!(archive_page.items[0].mailbox_role, FolderRole::Archive);
    // Header copy reuses same logical message; Message-ID dedupe keeps one row.
    let msg_rows: i64 = store
        .connection()
        .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
        .expect("count");
    assert_eq!(msg_rows, 1);
}

#[test]
fn delete_and_remove_account_clean_fts() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
    seed_account(&store, "b", ProviderKind::Yandex, "b@yandex.ru");
    let inbox_a = store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("inbox");
    let inbox_b = store
        .upsert_mailbox("b", "INBOX", FolderRole::Inbox)
        .expect("inbox");
    let a = store
        .upsert_incoming_batch(
            "a",
            &inbox_a.id,
            &[incoming(
                1,
                1,
                "Удалить",
                "А",
                "a@x",
                100,
                Some("удаляемое"),
                MessageFlags::default(),
                Some("<d@x>"),
                None,
                &[],
            )],
        )
        .expect("a");
    store
        .upsert_incoming_batch(
            "b",
            &inbox_b.id,
            &[incoming(
                1,
                1,
                "Оставить",
                "Б",
                "b@x",
                100,
                Some("оставляемое"),
                MessageFlags::default(),
                Some("<k@x>"),
                None,
                &[],
            )],
        )
        .expect("b");

    let op = store
        .delete_placement_local(a[0].message_id, &inbox_a.id)
        .expect("delete")
        .expect("op");
    assert_eq!(op.kind, "delete");
    assert_eq!(
        store
            .list_messages(&UnifiedQuery::unified_inbox())
            .expect("all")
            .total,
        1
    );

    store.remove_account("b").expect("remove account");
    assert!(store.get_account("b").expect("get").is_none());
    assert!(store.list_mailboxes("b").expect("mailboxes").is_empty());
    let fts: i64 = store
        .connection()
        .query_row("SELECT COUNT(*) FROM message_fts", [], |r| r.get(0))
        .expect("fts");
    assert_eq!(fts, 0);
    // Account "b" had no operations; account "a" keeps its queued delete.
    let pending = store.count_pending_ops(None).expect("pending");
    assert_eq!(pending, 1);
    assert!(store.list_pending_ops("b").expect("b ops").is_empty());
    assert_eq!(store.list_pending_ops("a").expect("a ops").len(), 1);
}

#[test]
fn prune_and_uidvalidity_reset_work() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
    let inbox = store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("inbox");
    let msgs: Vec<_> = (1..=3)
        .map(|uid| {
            incoming(
                uid,
                7,
                &format!("msg {uid}"),
                "A",
                "a@x",
                100 + uid as i64,
                Some("body"),
                MessageFlags::default(),
                Some(&format!("<{uid}@x>")),
                None,
                &[],
            )
        })
        .collect();
    store
        .upsert_incoming_batch("a", &inbox.id, &msgs)
        .expect("insert");
    store
        .update_mailbox_sync_state(&inbox.id, Some(7), Some(4), None, dt(500))
        .expect("state");
    let removed = store.prune_mailbox(&inbox.id, 7, &[2, 3]).expect("prune");
    assert_eq!(removed, 1);
    let page = store
        .list_messages(&UnifiedQuery {
            collapse_threads: false,
            ..UnifiedQuery::unified_inbox()
        })
        .expect("page");
    assert_eq!(page.total, 2);

    // UIDVALIDITY changed: prune with a different validity drops old placements.
    let removed = store.prune_mailbox(&inbox.id, 8, &[10]).expect("prune2");
    assert_eq!(removed, 2);
    let page = store
        .list_messages(&UnifiedQuery::unified_inbox())
        .expect("page");
    assert_eq!(page.total, 0);

    store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("inbox");
    let removed = store.prune_mailbox(&inbox.id, 9, &[]).expect("empty keep");
    assert_eq!(removed, 0);
    store.reset_mailbox(&inbox.id).expect("reset");
    let mailbox = store.get_mailbox(&inbox.id).expect("get").expect("exists");
    assert!(mailbox.uidvalidity.is_none());
    assert_eq!(mailbox.unread_count, 0);
}

#[test]
fn outbox_round_trip() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
    let to = vec![Address::new(Some("Анна"), "anna@example.org")];
    let id = store
        .enqueue_outbox(
            "a",
            b"raw mime",
            "a@gmail.com",
            &to,
            &[],
            &[],
            "Тема",
            "Превью",
        )
        .expect("enqueue");
    let items = store.list_outbox(Some("a")).expect("list");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].raw_mime, b"raw mime");
    assert_eq!(items[0].to_addrs, vec!["anna@example.org".to_string()]);
    assert_eq!(items[0].subject, "Тема");

    store
        .mark_outbox_failed(id, "temporary timeout")
        .expect("fail");
    let items = store.list_outbox(Some("a")).expect("list");
    assert_eq!(items[0].attempts, 1);
    assert_eq!(items[0].last_error.as_deref(), Some("temporary timeout"));

    store.mark_outbox_sent(id).expect("sent");
    assert!(store.list_outbox(Some("a")).expect("list").is_empty());
}

#[test]
fn persists_across_reopen() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("mail.sqlite3");
    let message_id;
    {
        let store = Store::open(&path).expect("open");
        seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
        let inbox = store
            .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
            .expect("inbox");
        let out = store
            .upsert_incoming_batch(
                "a",
                &inbox.id,
                &[incoming(
                    1,
                    1,
                    "Сохраниться",
                    "А",
                    "a@x",
                    123456,
                    Some("тело письма"),
                    MessageFlags::default(),
                    Some("<save@x>"),
                    None,
                    &[],
                )],
            )
            .expect("insert");
        message_id = out[0].message_id;
    }
    let reopened = Store::open(&path).expect("reopen");
    let detail = reopened
        .get_message_detail(message_id, None)
        .expect("detail")
        .expect("present");
    assert_eq!(detail.summary.subject, "Сохраниться");
    assert_eq!(detail.body_text, "тело письма");
    let search = reopened
        .list_messages(&UnifiedQuery {
            search: Some("сохран".into()),
            ..UnifiedQuery::unified_inbox()
        })
        .expect("search");
    assert_eq!(search.total, 1);
}

#[test]
fn invalid_move_between_accounts_is_rejected() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
    seed_account(&store, "b", ProviderKind::Yandex, "b@yandex.ru");
    let inbox_a = store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("inbox");
    let archive_b = store
        .upsert_mailbox("b", "Archive", FolderRole::Archive)
        .expect("archive");
    let out = store
        .upsert_incoming_batch(
            "a",
            &inbox_a.id,
            &[incoming(
                1,
                1,
                "x",
                "A",
                "a@x",
                100,
                Some("b"),
                MessageFlags::default(),
                Some("<x@x>"),
                None,
                &[],
            )],
        )
        .expect("insert");
    let err = store
        .move_message_local(out[0].message_id, &inbox_a.id, &archive_b.id)
        .expect_err("must fail");
    assert!(matches!(err, StoreError::Invalid(_)));
}

#[test]
fn not_found_operations_are_safe() {
    let store = Store::open_in_memory().expect("open");
    assert!(
        store
            .get_message_detail(999, None)
            .expect("detail")
            .is_none()
    );
    assert!(
        store
            .set_flag_local(999, "mbx_missing", FlagChange::Seen, true)
            .expect("flag")
            .is_none()
    );
    assert!(
        store
            .move_message_local(999, "a", "b")
            .expect("move")
            .is_none()
    );
    assert!(!store.remove_pending_op(12345).expect("op"));
}

#[test]
fn inline_image_attachments_are_listed_by_content_id() {
    let store = Store::open_in_memory().expect("open");
    seed_account(&store, "a", ProviderKind::Gmail, "a@gmail.com");
    let inbox = store
        .upsert_mailbox("a", "INBOX", FolderRole::Inbox)
        .expect("inbox");
    let mut msg = incoming(
        1,
        10,
        "Письмо с логотипом",
        "Магазин",
        "shop@example.org",
        1_700_000_100,
        Some("Текст"),
        MessageFlags::default(),
        Some("<m@x>"),
        None,
        &[],
    );
    msg.parsed.attachments = vec![
        ParsedAttachment {
            filename: "logo.png".into(),
            mime: "image/png".into(),
            size_bytes: 4,
            content_id: Some("logo@x".into()),
            is_inline: true,
            data: Some(vec![0x89, b'P', b'N', b'G']),
        },
        ParsedAttachment {
            filename: "doc.pdf".into(),
            mime: "application/pdf".into(),
            size_bytes: 4,
            content_id: None,
            is_inline: false,
            data: Some(vec![1, 2, 3, 4]),
        },
        ParsedAttachment {
            filename: "photo.jpg".into(),
            mime: "image/jpeg".into(),
            size_bytes: 3,
            content_id: None,
            is_inline: false,
            data: Some(vec![0xFF, 0xD8, 0xFF]),
        },
    ];
    let out = store
        .upsert_incoming_batch("a", &inbox.id, &[msg])
        .expect("insert");
    let rows = store
        .list_inline_attachments(out[0].message_id)
        .expect("inline attachments");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].content_id, "logo@x");
    assert_eq!(rows[0].filename, "logo.png");
    assert_eq!(rows[0].mime, "image/png");
    assert_eq!(rows[0].data, vec![0x89, b'P', b'N', b'G']);
    assert!(
        store
            .list_inline_attachments(999_999)
            .expect("missing message")
            .is_empty()
    );
}
