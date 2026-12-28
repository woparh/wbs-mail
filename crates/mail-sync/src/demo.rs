//! Built-in demo data: four mailboxes (Gmail, Яндекс Почта, VK Mail, Outlook) with realistic
//! messages so the desktop app can be explored without real credentials.
//!
//! Everything here is synthetic. Addresses use the reserved `.example`/`.example.org` domains
//! except the account's own demo address; no real passwords or tokens exist.

use chrono::{DateTime, Duration, Utc};
use wbs_mail_domain::{Account, AuthKind, FolderRole, MessageFlags, ProviderKind, preset_for};

use crate::mock::{MockBackend, RawEmailSpec, raw_email};

/// Placeholder secret stored for demo accounts in the in-memory secret store.
pub const DEMO_SECRET: &str = "demo-mode-not-a-real-password";

pub const GMAIL_ID: &str = "demo-gmail";
pub const YANDEX_ID: &str = "demo-yandex";
pub const VK_ID: &str = "demo-vkmail";
pub const OUTLOOK_ID: &str = "demo-outlook";

const GMAIL_EMAIL: &str = "andrey.khrapov@gmail.com";
const YANDEX_EMAIL: &str = "andrey.khrapov@yandex.ru";
const VK_EMAIL: &str = "andrey.khrapov@mail.ru";
const OUTLOOK_EMAIL: &str = "andrey.khrapov@outlook.com";

fn demo_account(
    id: &str,
    email: &str,
    display_name: &str,
    provider: ProviderKind,
    color: &str,
    created_days_ago: i64,
    now: DateTime<Utc>,
) -> Account {
    let preset = preset_for(provider);
    Account {
        id: id.to_string(),
        email: email.to_string(),
        display_name: display_name.to_string(),
        provider,
        color: color.to_string(),
        imap: preset.imap.clone(),
        smtp: preset.smtp.clone(),
        username: preset.imap_login(email),
        smtp_username: Some(preset.smtp_login(email)),
        auth_kind: AuthKind::AppPassword,
        created_at: now - Duration::days(created_days_ago),
    }
}

/// Accounts shown in demo mode.
pub fn demo_accounts() -> Vec<Account> {
    let now = Utc::now();
    vec![
        demo_account(
            GMAIL_ID,
            GMAIL_EMAIL,
            "Андрей Храпов",
            ProviderKind::Gmail,
            "#ff6b5b",
            420,
            now,
        ),
        demo_account(
            YANDEX_ID,
            YANDEX_EMAIL,
            "Андрей Храпов",
            ProviderKind::Yandex,
            "#f59e0b",
            310,
            now,
        ),
        demo_account(
            VK_ID,
            VK_EMAIL,
            "Андрей Храпов",
            ProviderKind::VkMail,
            "#22d3ee",
            180,
            now,
        ),
        demo_account(
            OUTLOOK_ID,
            OUTLOOK_EMAIL,
            "Андрей Храпов",
            ProviderKind::Outlook,
            "#6366f1",
            75,
            now,
        ),
    ]
}

fn unread() -> MessageFlags {
    MessageFlags::default()
}

fn read() -> MessageFlags {
    MessageFlags {
        seen: true,
        ..Default::default()
    }
}

fn unread_flagged() -> MessageFlags {
    MessageFlags {
        flagged: true,
        ..Default::default()
    }
}

fn read_answered() -> MessageFlags {
    MessageFlags {
        seen: true,
        answered: true,
        ..Default::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn add(
    backend: &MockBackend,
    account: &Account,
    mailbox: &str,
    from_name: &str,
    from_email: &str,
    subject: &str,
    when: DateTime<Utc>,
    message_id: &str,
    in_reply_to: Option<&str>,
    references: &[&str],
    text: &str,
    html: Option<&str>,
    attachment: Option<(&str, &str, &[u8])>,
    flags: MessageFlags,
) {
    let raw = raw_email(&RawEmailSpec {
        from_name,
        from_email,
        to_name: &account.display_name,
        to_email: &account.email,
        subject,
        date_epoch: when.timestamp(),
        text,
        html,
        attachment,
        message_id,
        in_reply_to,
        references,
    });
    backend.push_message(&account.id, mailbox, raw, flags, when);
}

impl MockBackend {
    /// Creates a mock backend populated with the demo accounts and messages.
    pub fn with_demo() -> Self {
        demo_backend()
    }
}

/// Creates a mock backend populated with the demo accounts and messages.
pub fn demo_backend() -> MockBackend {
    let backend = MockBackend::new();
    let accounts = demo_accounts();
    let now = Utc::now();

    // ----- Gmail -----
    backend.insert_account(
        GMAIL_ID,
        &[
            ("INBOX", FolderRole::Inbox),
            ("Отправленные", FolderRole::Sent),
            ("Черновики", FolderRole::Drafts),
            ("Корзина", FolderRole::Trash),
            ("Спам", FolderRole::Junk),
            ("Вся почта", FolderRole::All),
        ],
    );
    let acc = &accounts[0];
    let design_root = "<demo-design-root@wbs.mail>";
    add(
        &backend,
        acc,
        "INBOX",
        "GitHub",
        "notifications@github.com",
        "WBS Kit 2.4.0 — релиз готов к проверке",
        now - Duration::minutes(12),
        "<demo-gh-release@wbs.mail>",
        None,
        &[],
        "Привет, andrey-khrapov!\n\nРелиз WBS Kit 2.4.0 собран и опубликован как черновик. В сборку вошли обновлённый Launcher, тёмная тема Amethyst и три исправления синхронизации профилей.\n\nПроверь список изменений перед публикацией. Если всё в порядке, нажми Publish release.",
        Some(
            "<p>Привет, <b>andrey-khrapov</b>!</p><p>Релиз <b>WBS Kit 2.4.0</b> собран и опубликован как черновик.</p><ul><li>обновлённый Launcher;</li><li>тёмная тема Amethyst;</li><li>три исправления синхронизации профилей.</li></ul><p>Проверь список изменений перед публикацией.</p>",
        ),
        None,
        unread(),
    );
    add(
        &backend, acc, "INBOX",
        "Анна Соколова", "anna.sokolova@example.org",
        "Макет нового инбокса WBS Mail",
        now - Duration::minutes(38),
        design_root, None, &[],
        "Андрей, привет!\n\nСобрала третий вариант макета: объединённая лента, письма сгруппированы в цепочки, у каждого аккаунта свой цветной индикатор. Во вложении — заметки к макету.\n\nПосмотри, пожалуйста, до вечера: хочу успеть собрать прототип к пятнице.\n\nАнна",
        None,
        Some(("заметки-к-макету.txt", "text/plain", "WBS Mail, макет v3\n\n1. Левая панель: аккаунты и папки.\n2. Центр: единая лента писем.\n3. Справа: чтение без перезагрузки.\n4. Акцент: аметист #8b5cf6, стеклянные панели.\n".as_bytes())),
        unread_flagged(),
    );
    add(
        &backend,
        acc,
        "INBOX",
        "Анна Соколова",
        "anna.sokolova@example.org",
        "Re: Макет нового инбокса WBS Mail",
        now - Duration::hours(2),
        "<demo-design-reply@wbs.mail>",
        Some(design_root),
        &[design_root],
        "Спасибо, что посмотрел! Тогда фиксируем третий вариант. Скажи только, оставлять ли список писем двухстрочным на ноутбуках или включить компактный режим по умолчанию.",
        None,
        None,
        read_answered(),
    );
    add(
        &backend, acc, "INBOX",
        "WopBlockStudio", "studio@wopblockstudio.example",
        "Счёт на оплату хостинга за декабрь",
        now - Duration::hours(5),
        "<demo-hosting-invoice@wbs.mail>", None, &[],
        "Добрый день!\n\nНаправляем счёт на оплату хостинга за декабрь. Сумма к оплате — 2 400 ₽, срок — до 28 декабря.\n\nВо вложении текст счёта для отчётности.",
        None,
        Some(("счёт-декабрь.txt", "text/plain", "Счёт № 2026-12-114\nУслуга: хостинг серверов WBS\nСумма: 2 400,00 ₽\nСрок оплаты: до 28 декабря 2026 года\n".as_bytes())),
        read(),
    );
    add(
        &backend,
        acc,
        "INBOX",
        "Telegram",
        "no-reply@telegram.example",
        "Новые сообщения в канале WBS",
        now - Duration::hours(9),
        "<demo-telegram@wbs.mail>",
        None,
        &[],
        "В канале WBS 4 новых сообщения. Анонс зимнего ивента, опрос по следующему обновлению и подборка лучших построек недели.",
        None,
        None,
        unread(),
    );
    add(
        &backend,
        acc,
        "INBOX",
        "Дмитрий Орлов",
        "dmitry.orlov@example.org",
        "Смена на подстанции №14",
        now - Duration::days(1) - Duration::hours(3),
        "<demo-shift@wbs.mail>",
        None,
        &[],
        "Андрей, привет. В четверг меняемся сменами: я выхожу в ночь, ты — в день. Проверка оборудования в 08:30, допуск уже согласован.\n\nЕсли планы поменялись — набери.",
        None,
        None,
        read(),
    );
    add(
        &backend,
        acc,
        "Отправленные",
        "Андрей Храпов",
        GMAIL_EMAIL,
        "Re: Макет нового инбокса WBS Mail",
        now - Duration::minutes(95),
        "<demo-design-my-reply@wbs.mail>",
        Some("<demo-design-reply@wbs.mail>"),
        &[design_root, "<demo-design-reply@wbs.mail>"],
        "Анна, третий вариант отличный. Давай оставим двухстрочный список и добавим компактный переключатель в настройках. По срокам всё в силе.",
        None,
        None,
        read(),
    );
    add(
        &backend,
        acc,
        "Вся почта",
        "Ozon",
        "noreply@ozon.example",
        "Заказ доставлен",
        now - Duration::days(3),
        "<demo-order@wbs.mail>",
        None,
        &[],
        "Ваш заказ № 884213 доставлен в пункт выдачи. Заберите его в течение трёх дней. Код получения — в приложении.",
        None,
        None,
        read(),
    );
    add(
        &backend,
        acc,
        "Корзина",
        "Лотерея Удачи",
        "win@lottery.example",
        "Вы выиграли автомобиль!",
        now - Duration::days(2),
        "<demo-trash@wbs.mail>",
        None,
        &[],
        "Чтобы получить приз, перейдите по ссылке и оплатите доставку. Это письмо перемещено в корзину.",
        None,
        None,
        read(),
    );
    add(
        &backend,
        acc,
        "Спам",
        "Кредитный брокер",
        "offer@credit.example",
        "Лучшие кредитные предложения недели",
        now - Duration::days(2) - Duration::hours(1),
        "<demo-spam@wbs.mail>",
        None,
        &[],
        "Одобрение без отказа и звонков. Оставьте заявку прямо сейчас.",
        None,
        None,
        unread(),
    );
    add(
        &backend,
        acc,
        "Черновики",
        "Андрей Храпов",
        GMAIL_EMAIL,
        "Идеи для стрима на выходные",
        now - Duration::hours(4),
        "<demo-draft-weekend@wbs.mail>",
        None,
        &[],
        "1. Показать новый HUD в Minecraft.\n2. Собрать автоматическую ферму.\n3. Ответить на вопросы зрителей.",
        None,
        None,
        MessageFlags {
            draft: true,
            ..Default::default()
        },
    );

    // ----- Яндекс Почта -----
    backend.insert_account(
        YANDEX_ID,
        &[
            ("INBOX", FolderRole::Inbox),
            ("Отправленные", FolderRole::Sent),
            ("Черновики", FolderRole::Drafts),
            ("Корзина", FolderRole::Trash),
            ("Спам", FolderRole::Junk),
            ("Архив", FolderRole::Archive),
        ],
    );
    let acc = &accounts[1];
    let firmware_root = "<demo-firmware-root@wbs.mail>";
    add(
        &backend, acc, "INBOX",
        "Иван Петров", "ivan.petrov@example.org",
        "Прошивка WB-Controller 1.8.2",
        now - Duration::hours(6),
        firmware_root, None, &[],
        "Привет! Собрал прошивку 1.8.2 для контроллера подсветки. Добавил плавное затухание и поддержку двух независимых зон.\n\nСписок изменений во вложении. Прошей, пожалуйста, тестовый стенд до выходных.",
        None,
        Some(("wb-controller-1.8.2-changelog.txt", "text/plain", "WB-Controller 1.8.2\n- плавное затухание (300 мс)\n- две независимые зоны подсветки\n- исправлен дрейф ШИМ при нагреве\n- минимальная прошивка для загрузчика 1.4\n".as_bytes())),
        read(),
    );
    add(
        &backend,
        acc,
        "INBOX",
        "Иван Петров",
        "ivan.petrov@example.org",
        "Re: Прошивка WB-Controller 1.8.2",
        now - Duration::minutes(25),
        "<demo-firmware-reply@wbs.mail>",
        Some(firmware_root),
        &[firmware_root],
        "Забыл добавить: на стенде стоит загрузчик 1.3, его нужно обновить первым, иначе контроллер не примет прошивку. Инструкция в том же файле.",
        None,
        None,
        unread(),
    );
    add(
        &backend,
        acc,
        "INBOX",
        "Оля, стрим-менеджер",
        "olya@wopblockstudio.example",
        "Расписание стримов на неделю",
        now - Duration::days(1),
        "<demo-schedule@wbs.mail>",
        None,
        &[],
        "Андрей, расписание на неделю:\n\n• вторник, 19:00 — Minecraft, новая ферма;\n• четверг, 20:00 — разбор обновления WBS Kit;\n• суббота, 18:00 — большой стрим с розыгрышем.\n\nНапиши, если что-то нужно поправить.",
        None,
        None,
        read(),
    );
    add(
        &backend,
        acc,
        "Отправленные",
        "Андрей Храпов",
        YANDEX_EMAIL,
        "Смета на электрику",
        now - Duration::days(2),
        "<demo-estimate@wbs.mail>",
        None,
        &[],
        "Добрый день! Направляю смету на монтаж проводки в студии. Всего 8 точек и отдельная линия на серверную. Итого — 34 500 ₽ с материалами.",
        None,
        None,
        read(),
    );
    add(
        &backend,
        acc,
        "Архив",
        "ИП Смирнов",
        "smirnov@example.org",
        "Договор аренды студии (скан)",
        now - Duration::days(12),
        "<demo-lease@wbs.mail>",
        None,
        &[],
        "Договор подписан с обеих сторон. Один экземпляр направляю вам. Срок действия — до конца следующего года.",
        None,
        Some((
            "dogovor-arendy.txt",
            "text/plain",
            "Договор аренды студии № 14/26\nАрендатор: WopBlockStudio\nСрок: 12 месяцев\n"
                .as_bytes(),
        )),
        read(),
    );

    // ----- VK Mail -----
    backend.insert_account(
        VK_ID,
        &[
            ("INBOX", FolderRole::Inbox),
            ("Отправленные", FolderRole::Sent),
            ("Черновики", FolderRole::Drafts),
            ("Корзина", FolderRole::Trash),
            ("Спам", FolderRole::Junk),
            ("Архив", FolderRole::Archive),
        ],
    );
    let acc = &accounts[2];
    add(
        &backend,
        acc,
        "INBOX",
        "Команда VK Mail",
        "team@mail.example",
        "Пароль для внешнего приложения создан",
        now - Duration::hours(1),
        "<demo-vk-app-password@wbs.mail>",
        None,
        &[],
        "Здравствуйте! Для вашего аккаунта создан пароль для внешнего приложения. Если вы не создавали пароль, смените основной пароль и завершите все сеансы.\n\nЭто демонстрационное письмо, пароль в нём не указывается.",
        None,
        None,
        unread(),
    );
    add(
        &backend, acc, "INBOX",
        "Мария Лебедева", "maria.lebedeva@example.org",
        "Фото со съёмок нового баннера",
        now - Duration::hours(7),
        "<demo-banner@wbs.mail>", None, &[],
        "Привет! Отправила первый вариант баннера для оформления канала. Нужно твоё мнение по цветам: оставляем аметист или пробуем коралловый?",
        None,
        Some(("banner-preview.svg", "image/svg+xml", b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"320\" height=\"180\" viewBox=\"0 0 320 180\"><defs><linearGradient id=\"g\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\"><stop offset=\"0\" stop-color=\"#c4a9ff\"/><stop offset=\".55\" stop-color=\"#8b5cf6\"/><stop offset=\"1\" stop-color=\"#22d3ee\"/></linearGradient></defs><rect width=\"320\" height=\"180\" rx=\"24\" fill=\"#0a0e1e\"/><circle cx=\"250\" cy=\"40\" r=\"90\" fill=\"url(#g)\" opacity=\".55\"/><text x=\"28\" y=\"104\" font-family=\"Segoe UI, sans-serif\" font-size=\"34\" font-weight=\"700\" fill=\"#eef2ff\">WBS</text><text x=\"28\" y=\"134\" font-family=\"Segoe UI, sans-serif\" font-size=\"16\" fill=\"#98a3c8\">banner preview</text></svg>")),
        read(),
    );
    add(
        &backend,
        acc,
        "Архив",
        "ЖКХ Онлайн",
        "noreply@zhkh.example",
        "Квитанция ЖКХ за ноябрь",
        now - Duration::days(8),
        "<demo-zhkh@wbs.mail>",
        None,
        &[],
        "Квитанция за ноябрь сформирована. К оплате — 6 840 ₽. Показания счётчиков переданы автоматически.",
        None,
        None,
        read(),
    );

    // ----- Outlook -----
    backend.insert_account(
        OUTLOOK_ID,
        &[
            ("INBOX", FolderRole::Inbox),
            ("Sent Items", FolderRole::Sent),
            ("Drafts", FolderRole::Drafts),
            ("Deleted Items", FolderRole::Trash),
            ("Junk Email", FolderRole::Junk),
            ("Archive", FolderRole::Archive),
        ],
    );
    let acc = &accounts[3];
    let imap_root = "<demo-imap-root@wbs.mail>";
    add(
        &backend,
        acc,
        "INBOX",
        "Microsoft Account",
        "account@microsoft.example",
        "Безопасность аккаунта: новый вход",
        now - Duration::hours(20),
        "<demo-ms-signin@wbs.mail>",
        None,
        &[],
        "Выполнен вход в учётную запись с нового устройства. Если это были не вы, смените пароль и проверьте активные сеансы.",
        None,
        None,
        unread(),
    );
    add(
        &backend,
        acc,
        "INBOX",
        "Алексей Громов",
        "alexey.gromov@example.org",
        "Вопрос по интеграции IMAP в WBS Mail",
        now - Duration::days(1) - Duration::hours(5),
        imap_root,
        None,
        &[],
        "Привет, Андрей!\n\nПосмотрел прототип WBS Mail, выглядит очень аккуратно. Подскажи, как планируешь работать с большими ящиками:\n\n1. Заголовки писем загружаются сразу, а тело — по клику.\n2. Для флагов используешь стандартные системные флаги IMAP.\n3. Перемещения — через UID MOVE, если сервер его поддерживает.\n\nИнтересно, как решаешь конфликт локальных действий и сервера. Ответь, когда будет время.",
        Some(
            "<p>Привет, Андрей!</p><p>Посмотрел прототип <b>WBS Mail</b>, выглядит очень аккуратно. Подскажи, как планируешь работать с большими ящиками:</p><ol><li>Заголовки писем загружаются сразу, а тело — по клику.</li><li>Для флагов используются стандартные системные флаги IMAP.</li><li>Перемещения — через <code>UID MOVE</code>, если сервер его поддерживает.</li></ol><p>Ответь, когда будет время.</p>",
        ),
        None,
        read(),
    );
    add(
        &backend,
        acc,
        "Sent Items",
        "Андрей Храпов",
        OUTLOOK_EMAIL,
        "Re: Вопрос по интеграции IMAP в WBS Mail",
        now - Duration::days(1) - Duration::hours(4),
        "<demo-imap-reply@wbs.mail>",
        Some(imap_root),
        &[imap_root],
        "Алексей, привет! Да, всё верно: заголовки сразу, тела лениво, флаги — системные. Локальные действия попадают в очередь и повторяются после синхронизации. Если UIDVALIDITY изменился, кеш папки сбрасывается. Скоро покажу демо.",
        None,
        None,
        read(),
    );
    add(
        &backend,
        acc,
        "Junk Email",
        "Служба безопасности",
        "security@bank-alert.example",
        "Ваш аккаунт будет заблокирован",
        now - Duration::days(2),
        "<demo-phishing@wbs.mail>",
        None,
        &[],
        "Срочно подтвердите данные карты по ссылке, иначе вход будет ограничен. Это демонстрация спама.",
        None,
        None,
        unread(),
    );
    add(
        &backend,
        acc,
        "Archive",
        "Мониторинг серверов",
        "monitoring@wopblockstudio.example",
        "Отчёт по нагрузке на сервер за ноябрь",
        now - Duration::days(9),
        "<demo-monitoring@wbs.mail>",
        None,
        &[],
        "Средняя загрузка CPU — 18%, пиковая — 64% во время стрима. Доступность сервисов — 99,95%. Инцидентов не зафиксировано.",
        None,
        None,
        read(),
    );

    backend
}
