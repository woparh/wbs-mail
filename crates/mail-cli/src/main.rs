//! `wbs-mail` — headless CLI for the WBS Mail engine.
//!
//! It can seed the built-in demo database, inspect the local store and synchronize a real
//! IMAP/SMTP account. Secrets are never accepted as command-line arguments: they come from the
//! `WBSMAIL_SECRET` environment variable, stdin (`--password-stdin`) or an OAuth 2.0 login.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;
use clap::{Args, Parser, Subcommand};
use wbs_mail_domain::{
    Account, AccountOverview, AuthKind, ConnectionSecurity, FolderRole, InboxPage, MessageDetail,
    OAuthProviderKind, ProviderKind, ServerConfig, UnifiedQuery, preset_for,
};
#[cfg(windows)]
use wbs_mail_protocol::KeyringSecretStore;
use wbs_mail_protocol::{
    DEFAULT_LOOPBACK_PORT, MemorySecretStore, OAuthConfig, OAuthSession, Secret, SharedSecretStore,
};
use wbs_mail_store::Store;
use wbs_mail_sync::{
    Engine, ImapBackend, MockBackend, SyncReport, account_id_for_email, build_account,
};

#[derive(Parser)]
#[command(
    name = "wbs-mail",
    version,
    about = "WBS Mail: движок почтового клиента (демо, локальный кеш, IMAP/SMTP-синхронизация)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Показать поддерживаемые провайдеры и их серверы.
    Presets {
        #[arg(long)]
        json: bool,
    },
    /// Заполнить локальную базу демонстрационными аккаунтами и письмами.
    Demo {
        #[arg(long, default_value = "wbs-mail-demo.sqlite3")]
        data: PathBuf,
        #[arg(long, default_value_t = 12)]
        limit: u32,
    },
    /// Показать единую ленту из локальной базы.
    Inbox {
        #[arg(long)]
        data: PathBuf,
        /// Фильтр по идентификатору аккаунта (можно несколько раз).
        #[arg(long)]
        account: Vec<String>,
        /// Папка: inbox, sent, drafts, trash, junk, archive, all, flagged.
        #[arg(long, default_value = "inbox")]
        role: String,
        #[arg(long)]
        unread: bool,
        #[arg(long)]
        flagged: bool,
        /// Полнотекстовый поиск (FTS5).
        #[arg(long)]
        search: Option<String>,
        #[arg(long, default_value_t = 25)]
        limit: u32,
        /// Показывать каждое письмо отдельно, не сворачивая в цепочки.
        #[arg(long)]
        flat: bool,
        #[arg(long)]
        json: bool,
    },
    /// Открыть письмо из локальной базы.
    Open {
        #[arg(long)]
        data: PathBuf,
        #[arg(long)]
        id: i64,
        #[arg(long)]
        json: bool,
    },
    /// Добавить реальный аккаунт и синхронизировать его по IMAP.
    Sync(SyncArgs),
    /// Войти через OAuth 2.0 (PKCE, loopback) и синхронизировать аккаунт.
    OAuthLogin(OAuthLoginArgs),
}

#[derive(Args)]
struct SyncArgs {
    #[arg(long)]
    data: PathBuf,
    #[arg(long)]
    email: String,
    /// gmail | yandex | vk_mail | outlook | icloud | yahoo | custom
    #[arg(long, default_value = "custom")]
    provider: String,
    /// password (пароль приложения) | oauth2 (JSON-набор токенов из OAuthLogin).
    #[arg(long, default_value = "password")]
    auth: String,
    #[arg(long)]
    display_name: Option<String>,
    /// Читать пароль/токен из stdin вместо переменной WBSMAIL_SECRET.
    #[arg(long)]
    password_stdin: bool,
    #[arg(long)]
    imap_host: Option<String>,
    #[arg(long)]
    imap_port: Option<u16>,
    /// tls (993) | starttls (143)
    #[arg(long)]
    imap_security: Option<String>,
    #[arg(long)]
    smtp_host: Option<String>,
    #[arg(long)]
    smtp_port: Option<u16>,
    /// tls (465) | starttls (587)
    #[arg(long)]
    smtp_security: Option<String>,
    #[arg(long, default_value_t = 8)]
    prefetch_bodies: usize,
    #[arg(long, default_value_t = 262_144)]
    prefetch_max_bytes: u32,
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct OAuthLoginArgs {
    #[arg(long)]
    data: PathBuf,
    /// google | yandex | vk_mail | microsoft
    #[arg(long)]
    provider: String,
    /// Адрес почтового ящика этого провайдера.
    #[arg(long)]
    email: String,
    #[arg(long)]
    display_name: Option<String>,
    /// Loopback-порт для redirect URI (по умолчанию 53682).
    #[arg(long, default_value_t = DEFAULT_LOOPBACK_PORT)]
    port: u16,
    /// Не синхронизировать сразу после входа.
    #[arg(long)]
    no_sync: bool,
    #[arg(long)]
    json: bool,
}

fn main() {
    let cli = Cli::parse();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("не удалось запустить асинхронный runtime: {error}");
            std::process::exit(1);
        }
    };
    if let Err(error) = runtime.block_on(run(cli.command)) {
        eprintln!("Ошибка: {error}");
        std::process::exit(1);
    }
}

async fn run(command: Commands) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        Commands::Presets { json } => {
            cmd_presets(json)?;
        }
        Commands::Demo { data, limit } => {
            cmd_demo(&data, limit).await?;
        }
        Commands::Inbox {
            data,
            account,
            role,
            unread,
            flagged,
            search,
            limit,
            flat,
            json,
        } => {
            let store = Store::open(&data)?;
            let query = UnifiedQuery {
                role: FolderRole::parse(&role),
                account_ids: account,
                unread_only: unread,
                flagged_only: flagged,
                search,
                collapse_threads: !flat,
                limit,
                ..UnifiedQuery::unified_inbox()
            };
            let page = store.list_messages(&query)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&page)?);
            } else {
                print_page(&page);
            }
        }
        Commands::Open { data, id, json } => {
            let store = Store::open(&data)?;
            let detail = store
                .get_message_detail(id, None)?
                .ok_or_else(|| format!("письмо с id {id} не найдено"))?;
            if json {
                println!("{}", serde_json::to_string_pretty(&detail)?);
            } else {
                print_detail(&detail);
            }
        }
        Commands::Sync(args) => {
            cmd_sync(args).await?;
        }
        Commands::OAuthLogin(args) => {
            cmd_oauth_login(args).await?;
        }
    }
    Ok(())
}

fn parse_provider(value: &str) -> Result<ProviderKind, String> {
    match value.to_ascii_lowercase().as_str() {
        "gmail" => Ok(ProviderKind::Gmail),
        "yandex" | "yandex.ru" => Ok(ProviderKind::Yandex),
        "vk_mail" | "vk" | "mailru" | "mail.ru" => Ok(ProviderKind::VkMail),
        "outlook" | "microsoft" | "m365" => Ok(ProviderKind::Outlook),
        "icloud" | "i_cloud" => Ok(ProviderKind::ICloud),
        "yahoo" => Ok(ProviderKind::Yahoo),
        "custom" => Ok(ProviderKind::Custom),
        other => Err(format!(
            "неизвестный провайдер {other:?}; доступны: gmail, yandex, vk_mail, outlook, icloud, yahoo, custom"
        )),
    }
}

fn parse_auth(value: &str) -> Result<AuthKind, String> {
    match value.to_ascii_lowercase().as_str() {
        "password" | "app_password" | "app-password" => Ok(AuthKind::AppPassword),
        "oauth2" | "oauth" => Ok(AuthKind::OAuth2),
        other => Err(format!(
            "неизвестный способ входа {other:?}; доступны: password, oauth2"
        )),
    }
}

fn parse_security(value: &str) -> Result<ConnectionSecurity, String> {
    match value.to_ascii_lowercase().as_str() {
        "tls" | "ssl" | "implicit" => Ok(ConnectionSecurity::Tls),
        "starttls" | "start-tls" => Ok(ConnectionSecurity::StartTls),
        other => Err(format!(
            "неизвестный тип шифрования {other:?}; доступны: tls, starttls"
        )),
    }
}

fn read_secret(from_stdin: bool) -> Result<Secret, String> {
    let raw = if from_stdin {
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .map_err(|e| format!("не удалось прочитать секрет из stdin: {e}"))?;
        buffer
    } else {
        std::env::var("WBSMAIL_SECRET")
            .map_err(|_| "секрет не задан: установите переменную окружения WBSMAIL_SECRET или используйте --password-stdin".to_string())?
    };
    let trimmed = raw.trim_end_matches(['\r', '\n']);
    if trimmed.trim().is_empty() {
        return Err("пустой секрет".into());
    }
    Ok(Secret::new(trimmed.to_string()))
}

fn secret_store() -> SharedSecretStore {
    #[cfg(windows)]
    {
        Arc::new(KeyringSecretStore::new("wbs-mail-cli"))
    }
    #[cfg(not(windows))]
    {
        Arc::new(MemorySecretStore::new())
    }
}

/// Builds account settings for `sync`: preset + optional manual server overrides.
fn build_sync_account(args: &SyncArgs, auth_kind: AuthKind) -> Result<Account, String> {
    let provider = parse_provider(&args.provider)?;
    let preset = preset_for(provider);
    let now = Utc::now();
    let mut account = if provider == ProviderKind::Custom {
        let email = args.email.trim();
        let Some((local, domain)) = email.rsplit_once('@') else {
            return Err("укажите корректный адрес электронной почты".into());
        };
        if local.is_empty()
            || !domain.contains('.')
            || email.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err("укажите корректный адрес электронной почты".into());
        }
        let imap_host = args.imap_host.clone().unwrap_or_default();
        let smtp_host = args.smtp_host.clone().unwrap_or_default();
        if imap_host.trim().is_empty() || smtp_host.trim().is_empty() {
            return Err("для своей почты укажите --imap-host и --smtp-host".into());
        }
        let display = args
            .display_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| local.to_string());
        Account {
            id: account_id_for_email(email),
            email: email.to_string(),
            display_name: display,
            provider,
            color: provider.suggested_color().to_string(),
            imap: ServerConfig::new(
                imap_host,
                args.imap_port.unwrap_or(preset.imap.port),
                preset.imap.security,
            ),
            smtp: ServerConfig::new(
                smtp_host,
                args.smtp_port.unwrap_or(preset.smtp.port),
                preset.smtp.security,
            ),
            username: email.to_string(),
            smtp_username: None,
            auth_kind,
            created_at: now,
        }
    } else {
        build_account(
            provider,
            &args.email,
            args.display_name.as_deref().unwrap_or(""),
            auth_kind,
            now,
        )
        .map_err(|e| e.to_string())?
    };
    if let Some(host) = &args.imap_host {
        account.imap.host = host.clone();
    }
    if let Some(port) = args.imap_port {
        account.imap.port = port;
    }
    if let Some(security) = &args.imap_security {
        account.imap.security = parse_security(security)?;
    }
    if let Some(host) = &args.smtp_host {
        account.smtp.host = host.clone();
    }
    if let Some(port) = args.smtp_port {
        account.smtp.port = port;
    }
    if let Some(security) = &args.smtp_security {
        account.smtp.security = parse_security(security)?;
    }
    Ok(account)
}

async fn cmd_sync(args: SyncArgs) -> Result<(), Box<dyn std::error::Error>> {
    let auth_kind = parse_auth(&args.auth)?;
    let account = build_sync_account(&args, auth_kind)?;
    let secret = read_secret(args.password_stdin)?;
    if auth_kind == AuthKind::OAuth2 && wbs_mail_protocol::OAuthTokens::decode(&secret).is_err() {
        return Err("для --auth oauth2 секрет должен быть JSON-набором токенов, сохранённым командой oauth-login".into());
    }
    let store = Store::open(&args.data)?;
    let engine = Engine::new(store, secret_store(), Arc::new(ImapBackend::new()))
        .with_prefetch(args.prefetch_bodies, args.prefetch_max_bytes);
    engine.add_account(&account, &secret)?;
    eprintln!(
        "Синхронизация {} через {}:{} (IMAP)…",
        account.email, account.imap.host, account.imap.port
    );
    let report = engine.sync_account(&account.id).await?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_report(&report);
    }
    Ok(())
}

async fn cmd_oauth_login(args: OAuthLoginArgs) -> Result<(), Box<dyn std::error::Error>> {
    let provider = match args.provider.to_ascii_lowercase().as_str() {
        "google" | "gmail" => (OAuthProviderKind::Google, ProviderKind::Gmail),
        "yandex" => (OAuthProviderKind::Yandex, ProviderKind::Yandex),
        "vk_mail" | "vk" | "mailru" | "mail" => (OAuthProviderKind::VkMail, ProviderKind::VkMail),
        "microsoft" | "outlook" | "m365" => (OAuthProviderKind::Microsoft, ProviderKind::Outlook),
        other => {
            return Err(format!(
                "OAuth не поддерживается для {other:?}; доступны: google, yandex, vk_mail, microsoft"
            )
            .into());
        }
    };
    let (oauth_kind, provider_kind) = provider;
    let account = build_account(
        provider_kind,
        &args.email,
        args.display_name.as_deref().unwrap_or(""),
        AuthKind::OAuth2,
        Utc::now(),
    )?;
    let config = OAuthConfig::for_provider(oauth_kind)?;
    let session = OAuthSession::start(config, args.port).await?;
    println!(
        "Откройте эту ссылку в браузере и подтвердите вход:\n\n{}\n",
        session.authorize_url()
    );
    println!("Ожидаю перенаправление на {} …", session.redirect_uri());
    let code = session
        .wait_for_callback(std::time::Duration::from_secs(300))
        .await?;
    let tokens = session.exchange_code(&code).await?;
    let encoded = tokens.encode();

    let store = Store::open(&args.data)?;
    let engine = Engine::new(store, secret_store(), Arc::new(ImapBackend::new()));
    engine.add_account(&account, &encoded)?;
    eprintln!("Вход выполнен, токены сохранены для {}.", account.email);
    if args.no_sync {
        if args.json {
            println!(
                "{}",
                serde_json::json!({ "account_id": account.id, "email": account.email, "synced": false })
            );
        }
        return Ok(());
    }
    let report = engine.sync_account(&account.id).await?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        eprintln!("Если синхронизация не удалась из-за истёкшего токена, повторите вход.");
        println!("{}", serde_json::to_string_pretty(&report)?);
    }
    Ok(())
}

async fn cmd_demo(data: &Path, limit: u32) -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::open(data)?;
    let secrets: SharedSecretStore = Arc::new(MemorySecretStore::new());
    let engine = Engine::new(store, secrets, Arc::new(MockBackend::with_demo()));
    let reports = engine.seed_demo().await?;
    println!("Демо-база готова: {}\n", data.display());
    for report in &reports {
        print_report(report);
    }
    let overviews = engine.list_accounts()?;
    print_accounts(&overviews);
    let page = engine.unified_inbox(&UnifiedQuery {
        limit,
        ..UnifiedQuery::unified_inbox()
    })?;
    print_page(&page);
    Ok(())
}

fn cmd_presets(json: bool) -> Result<(), Box<dyn std::error::Error>> {
    let presets = wbs_mail_domain::all_presets();
    if json {
        println!("{}", serde_json::to_string_pretty(presets)?);
        return Ok(());
    }
    for preset in presets {
        println!("{}  [{}]", preset.label, preset.kind.as_str());
        println!(
            "  IMAP: {}:{} ({:?})   SMTP: {}:{} ({:?})",
            preset.imap.host,
            preset.imap.port,
            preset.imap.security,
            preset.smtp.host,
            preset.smtp.port,
            preset.smtp.security
        );
        let modes: Vec<&str> = preset.auth_modes.iter().map(|m| m.label()).collect();
        println!("  Вход: {}", modes.join(", "));
        println!("  {}\n", preset.notes_ru);
    }
    Ok(())
}

fn print_report(report: &SyncReport) {
    println!(
        "{}: папок {}, новых писем {}, флагов обновлено {}, удалено {}, действий применено {}, ошибок действий {}",
        report.account_id,
        report.mailboxes_synced,
        report.new_messages,
        report.flags_updated,
        report.removed_messages,
        report.pending_applied,
        report.pending_failed
    );
    for error in &report.errors {
        println!("  ! {error}");
    }
}

fn print_accounts(accounts: &[AccountOverview]) {
    for item in accounts {
        let last_sync = item
            .last_synced_at
            .map(|d| d.format("%d.%m %H:%M").to_string())
            .unwrap_or_else(|| "—".to_string());
        println!(
            "  {} <{}> — непрочитанных {}, всего {}, синхронизация {}",
            item.account.display_name, item.account.email, item.unread, item.total, last_sync
        );
    }
    println!();
}

fn shorten(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        let mut out: String = flat.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn print_page(page: &InboxPage) {
    if page.items.is_empty() {
        println!("Писем нет.");
        return;
    }
    println!(
        "{:<3} {:<11} {:<24} {:<44} {:<16} {:>3}",
        "#", "Дата", "От", "Тема", "Аккаунт", "Непр."
    );
    for (index, item) in page.items.iter().enumerate() {
        let date = item
            .date
            .with_timezone(&chrono::Local)
            .format("%d.%m %H:%M")
            .to_string();
        let thread = if item.thread_count > 1 {
            format!(" ({})", item.thread_count)
        } else {
            String::new()
        };
        println!(
            "{:<3} {:<11} {:<24} {:<44} {:<16} {:>3}",
            index + 1,
            date,
            shorten(item.from.display_name(), 23),
            shorten(&format!("{}{}", item.subject, thread), 43),
            short_account(&item.account_email),
            item.thread_unread
        );
    }
    println!(
        "\nВсего {}; показано {}; следующий курсор: {}",
        page.total,
        page.items.len(),
        page.next_cursor.as_deref().unwrap_or("—")
    );
}

fn short_account(email: &str) -> String {
    let (local, domain) = email.split_once('@').unwrap_or((email, ""));
    let domain = match domain {
        "gmail.com" => "gmail",
        "yandex.ru" => "yandex",
        "mail.ru" => "mail.ru",
        "outlook.com" => "outlook",
        other => other,
    };
    shorten(&format!("{local}@{domain}"), 15)
}

fn print_detail(detail: &MessageDetail) {
    let s = &detail.summary;
    println!("Тема: {}", s.subject);
    println!("От: {} <{}>", s.from.display_name(), s.from.email);
    let to: Vec<String> = s.to.iter().map(|a| a.email.clone()).collect();
    println!("Кому: {}", to.join(", "));
    println!("Аккаунт: {} ({})", s.account_email, s.account_id);
    println!("Папка: {} [{:?}]", s.mailbox_name, s.mailbox_role);
    println!(
        "Дата: {}",
        s.date
            .with_timezone(&chrono::Local)
            .format("%d.%m.%Y %H:%M")
    );
    println!(
        "Флаги: прочитано={}, важное={}, отвечено={}",
        s.flags.seen, s.flags.flagged, s.flags.answered
    );
    if !detail.attachments.is_empty() {
        let names: Vec<String> = detail
            .attachments
            .iter()
            .map(|a| format!("{} ({}, {} Б)", a.filename, a.mime, a.size_bytes))
            .collect();
        println!("Вложения: {}", names.join("; "));
    }
    println!("---");
    if detail.has_body {
        println!("{}", detail.body_text);
    } else {
        println!("(тело письма ещё не загружено в локальный кеш)");
    }
    println!("---");
    println!("snippet: {}", s.snippet);
}
