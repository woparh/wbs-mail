//! RFC 5322 / MIME parsing (via `mail-parser`) and outgoing message building (via `mail-builder`).

use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Utc};
use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as BuilderAddress;
use mail_parser::{AddressList as ParserAddressList, MessageParser};
use sha2::{Digest, Sha256};
use wbs_mail_domain::{Address, ParsedAttachment, ParsedMessage, SendDraft};

use crate::error::{ProtocolError, ProtocolResult};

/// Snippet length in characters stored for list previews.
pub const SNIPPET_CHARS: usize = 180;

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Parses raw RFC 5322 bytes.
///
/// `header_only = true` is used for `BODY.PEEK[HEADER]` fetches: no body, snippet or
/// attachment data is produced. Invalid MIME never panics; if the parser rejects the bytes
/// a minimal [`ParsedMessage`] with the raw hash and size is returned.
pub fn parse_message(raw: &[u8], header_only: bool) -> ProtocolResult<ParsedMessage> {
    let parser = MessageParser::default();
    let parsed = if header_only {
        parser.parse_headers(raw)
    } else {
        parser.parse(raw)
    };
    let raw_sha256 = sha256_hex(raw);
    let Some(msg) = parsed else {
        if raw.is_empty() {
            return Err(ProtocolError::Mime("empty message".into()));
        }
        return Ok(ParsedMessage {
            raw_size: raw.len() as u64,
            raw_sha256,
            ..Default::default()
        });
    };

    let message_id = msg
        .message_id()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let in_reply_to = msg
        .in_reply_to()
        .and_then(|list| list.last().map(str::to_string))
        .filter(|s| !s.trim().is_empty());
    let references: Vec<String> = msg
        .references()
        .map(|list| {
            list.iter()
                .map(str::to_string)
                .filter(|s| !s.trim().is_empty())
                .collect()
        })
        .unwrap_or_default();

    let subject = msg
        .subject()
        .map(|s| s.replace(['\r', '\n'], " ").trim().to_string())
        .unwrap_or_default();
    let from = msg.from().and_then(|list| first_mailbox(&list));
    let to = collect_mailboxes(msg.to());
    let cc = collect_mailboxes(msg.cc());
    let bcc = collect_mailboxes(msg.bcc());
    let reply_to = msg.reply_to().and_then(|list| first_mailbox(&list));

    let date = msg
        .date()
        .and_then(|d| DateTime::<Utc>::from_timestamp(d.to_timestamp(), 0));

    let mut body_text = None;
    let mut body_html = None;
    let mut attachments = Vec::new();
    let mut has_attachments = false;

    if !header_only {
        body_html = msg.body_html(0).map(|c| c.into_owned());
        let raw_text = msg.body_text(0).map(|c| c.into_owned());
        body_text = match raw_text {
            Some(text) => Some(text),
            None => body_html.as_deref().and_then(html_to_text),
        };

        let list: Vec<_> = msg.attachments().collect();
        has_attachments = !list.is_empty();
        for (index, part) in list.iter().enumerate() {
            let content_type = part.content_type();
            let mime = match content_type {
                Some(ct) => match ct.subtype() {
                    Some(sub) if !sub.is_empty() => {
                        format!("{}/{}", ct.ctype(), sub).to_ascii_lowercase()
                    }
                    _ => format!("{}/octet-stream", ct.ctype()).to_ascii_lowercase(),
                },
                None => "application/octet-stream".to_string(),
            };
            let filename = part
                .attachment_name()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("attachment-{}", index + 1));
            let size_bytes = part.decoded_len() as u64;
            let data = if header_only {
                None
            } else {
                Some(part.decoded().into_owned())
            };
            attachments.push(ParsedAttachment {
                filename,
                mime,
                size_bytes,
                content_id: part
                    .content_id()
                    .map(|c| c.trim().trim_matches(['<', '>']).to_string()),
                is_inline: part.is_inline(),
                data,
            });
        }
    }

    let snippet = body_text.as_deref().map(make_snippet).unwrap_or_default();

    Ok(ParsedMessage {
        message_id,
        in_reply_to,
        references,
        subject,
        from,
        to,
        cc,
        bcc,
        reply_to,
        date,
        body_text: body_text.map(|t| normalize_newlines(&t)),
        body_html,
        snippet,
        has_attachments,
        attachments,
        raw_size: raw.len() as u64,
        raw_sha256,
    })
}

fn first_mailbox(list: &ParserAddressList<'_>) -> Option<Address> {
    let mailbox = list.mailboxes().next()?;
    let email = mailbox.address()?.trim();
    if email.is_empty() {
        return None;
    }
    Some(Address::new(mailbox.name().map(str::trim), email))
}

fn collect_mailboxes(list: Option<ParserAddressList<'_>>) -> Vec<Address> {
    let Some(list) = list else {
        return Vec::new();
    };
    list.mailboxes()
        .filter_map(|mb| {
            let email = mb.address()?.trim();
            if email.is_empty() {
                None
            } else {
                Some(Address::new(mb.name().map(str::trim), email))
            }
        })
        .collect()
}

/// Converts HTML to readable plain text for indexing, snippets and text-only previews.
pub fn html_to_text(html: &str) -> Option<String> {
    let text = html2text::from_read(html.as_bytes(), 100).ok()?;
    let collapsed = collapse_whitespace(&text);
    if collapsed.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One-line preview built from plain text, normalized whitespace, truncated on a char boundary.
pub fn make_snippet(text: &str) -> String {
    let collapsed = collapse_whitespace(text);
    let mut out: String = collapsed.chars().take(SNIPPET_CHARS).collect();
    if collapsed.chars().count() > SNIPPET_CHARS {
        out.push('…');
    }
    out
}

/// Validates a single-line header value: no CR/LF/NUL and bounded length.
fn validate_header_value(field: &str, value: &str) -> ProtocolResult<()> {
    if value.contains(['\r', '\n', '\0']) {
        return Err(ProtocolError::Mime(format!(
            "header {field} must not contain line breaks"
        )));
    }
    if value.len() > 998 {
        return Err(ProtocolError::Mime(format!("header {field} is too long")));
    }
    Ok(())
}

fn validate_address(field: &str, addr: &Address) -> ProtocolResult<()> {
    let email = addr.email.trim();
    if email.is_empty() || !email.contains('@') || email.starts_with('@') || email.ends_with('@') {
        return Err(ProtocolError::Mime(format!(
            "invalid e-mail address in {field}"
        )));
    }
    if email
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';'))
    {
        return Err(ProtocolError::Mime(format!(
            "invalid characters in e-mail address in {field}"
        )));
    }
    if let Some(name) = &addr.name {
        validate_header_value(field, name)?;
    }
    Ok(())
}

fn builder_addresses(
    field: &str,
    addrs: &[Address],
) -> ProtocolResult<Vec<BuilderAddress<'static>>> {
    let mut out = Vec::with_capacity(addrs.len());
    for addr in addrs {
        validate_address(field, addr)?;
        out.push(match &addr.name {
            Some(name) if !name.trim().is_empty() => {
                BuilderAddress::new_address(Some(name.clone()), addr.email.trim().to_string())
            }
            _ => BuilderAddress::new_address(None::<String>, addr.email.trim().to_string()),
        });
    }
    Ok(out)
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | '"' | '<' | '>' | '|' | '?' | '*'))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "attachment".to_string()
    } else {
        trimmed.chars().take(150).collect()
    }
}

/// Generates a globally unique Message-ID for a new outgoing message.
fn generate_message_id(from_email: &str) -> String {
    let domain = from_email
        .rsplit_once('@')
        .map(|(_, d)| d)
        .filter(|d| !d.is_empty())
        .unwrap_or("wbs.mail");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let pid = std::process::id();
    let digest =
        sha256_hex(format!("{}:{}:{}", now.as_nanos(), pid, now.subsec_nanos()).as_bytes());
    format!("<{}.{}@{domain}>", &digest[..24], &digest[24..32])
}

/// Builds the RFC 5322 bytes of an outgoing message and returns `(raw_mime, message_id_header)`.
///
/// Header fields are validated to prevent header injection (CR/LF). Addresses must contain a
/// plain `local@domain` form. Bcc recipients are NOT included in the MIME headers (they go into
/// the SMTP envelope only); callers pass `bcc` separately when sending.
pub fn build_outgoing_mime(from: &Address, draft: &SendDraft) -> ProtocolResult<(Vec<u8>, String)> {
    validate_address("From", from)?;
    validate_header_value("Subject", &draft.subject)?;
    if draft.to.is_empty() && draft.cc.is_empty() && draft.bcc.is_empty() {
        return Err(ProtocolError::Mime("message has no recipients".into()));
    }
    let to = builder_addresses("To", &draft.to)?;
    let cc = builder_addresses("Cc", &draft.cc)?;
    builder_addresses("Bcc", &draft.bcc)?;
    if let Some(irt) = &draft.in_reply_to {
        validate_header_value("In-Reply-To", irt)?;
    }
    for r in &draft.references {
        validate_header_value("References", r)?;
    }

    let message_id = generate_message_id(&from.email);
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default();

    let mut builder = MessageBuilder::new()
        .from(match &from.name {
            Some(name) if !name.trim().is_empty() => {
                BuilderAddress::new_address(Some(name.clone()), from.email.trim().to_string())
            }
            _ => BuilderAddress::new_address(None::<String>, from.email.trim().to_string()),
        })
        .to(to)
        .subject(draft.subject.clone())
        .date(now_secs)
        .message_id(message_id.clone());

    if !cc.is_empty() {
        builder = builder.cc(cc);
    }
    if let Some(irt) = &draft.in_reply_to {
        builder = builder.in_reply_to(irt.clone());
    }
    if !draft.references.is_empty() {
        builder = builder.references(draft.references.clone());
    }
    if !draft.body_text.is_empty() || draft.body_html.is_none() {
        builder = builder.text_body(draft.body_text.clone());
    }
    if let Some(html) = &draft.body_html {
        builder = builder.html_body(html.clone());
    }
    for attachment in &draft.attachments {
        let mime = if attachment.mime.contains('/') && !attachment.mime.contains(['\r', '\n']) {
            attachment.mime.clone()
        } else {
            "application/octet-stream".to_string()
        };
        builder = builder.attachment(
            mime,
            sanitize_filename(&attachment.filename),
            attachment.data.clone(),
        );
    }

    let raw = builder
        .write_to_vec()
        .map_err(|e| ProtocolError::Mime(format!("build message: {e}")))?;
    Ok((raw, message_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wbs_mail_domain::OutgoingAttachment;

    fn sample_from() -> Address {
        Address::new(Some("Андрей"), "andrey@example.org")
    }

    #[test]
    fn parses_plain_text_and_headers_with_cyrillic() {
        let raw = concat!(
            "From: =?UTF-8?B?0JDQvdC90LA=?= <anna@example.org>\r\n",
            "To: Andrey <andrey@example.org>\r\n",
            "Subject: =?UTF-8?B?0J/RgNC40LLQtdGCINC40Lcg0JzQvtGB0LrQstGL?=\r\n",
            "Date: Tue, 12 Nov 2024 10:00:00 +0300\r\n",
            "Message-ID: <abc@example.org>\r\n",
            "In-Reply-To: <root@example.org>\r\n",
            "References: <root@example.org> <abc@example.org>\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "\r\n",
            "Привет!   Это   тестовое письмо.\r\n"
        );
        let parsed = parse_message(raw.as_bytes(), false).expect("parse");
        assert_eq!(parsed.subject, "Привет из Москвы");
        assert_eq!(
            parsed.from.as_ref().map(|a| a.email.as_str()),
            Some("anna@example.org")
        );
        assert_eq!(
            parsed.from.as_ref().and_then(|a| a.name.as_deref()),
            Some("Анна")
        );
        assert_eq!(parsed.to.len(), 1);
        assert_eq!(parsed.to[0].name.as_deref(), Some("Andrey"));
        assert_eq!(parsed.message_id.as_deref(), Some("abc@example.org"));
        assert_eq!(parsed.in_reply_to.as_deref(), Some("root@example.org"));
        assert_eq!(
            parsed.references,
            vec![
                "root@example.org".to_string(),
                "abc@example.org".to_string()
            ]
        );
        assert_eq!(parsed.date.map(|d| d.timestamp()), Some(1731394800));
        assert!(
            parsed
                .body_text
                .as_deref()
                .expect("body")
                .contains("тестовое письмо")
        );
        assert_eq!(parsed.snippet, "Привет! Это тестовое письмо.");
        assert!(!parsed.has_attachments);
        assert_eq!(parsed.raw_sha256.len(), 64);
        assert_eq!(parsed.raw_size, raw.len() as u64);
    }

    #[test]
    fn html_only_body_gets_text_fallback_for_search() {
        let raw = concat!(
            "From: a@example.org\r\n",
            "Subject: HTML\r\n",
            "Content-Type: text/html; charset=utf-8\r\n",
            "\r\n",
            "<html><body><h1>Заголовок</h1><p>Текст <b>письма</b> для поиска.</p></body></html>"
        );
        let parsed = parse_message(raw.as_bytes(), false).expect("parse");
        assert!(parsed.body_html.as_deref().expect("html").contains("<h1>"));
        let text = parsed.body_text.as_deref().expect("fallback text");
        assert!(text.contains("Заголовок"), "text = {text:?}");
        assert!(text.contains("Текст письма для поиска."), "text = {text:?}");
        assert!(parsed.snippet.contains("Текст письма"));
    }

    #[test]
    fn header_only_fetch_has_no_body_or_attachments() {
        let raw = concat!(
            "From: a@example.org\r\n",
            "Subject: Только заголовки\r\n",
            "Content-Type: text/plain; charset=utf-8\r\n",
            "\r\n",
            "секретное тело\r\n"
        );
        let parsed = parse_message(raw.as_bytes(), true).expect("parse headers");
        assert_eq!(parsed.subject, "Только заголовки");
        assert!(parsed.body_text.is_none());
        assert!(parsed.body_html.is_none());
        assert!(parsed.snippet.is_empty());
        assert!(parsed.attachments.is_empty());
        assert!(!parsed.has_attachments);
    }

    #[test]
    fn empty_input_is_rejected() {
        assert!(parse_message(b"", false).is_err());
    }

    #[test]
    fn built_message_round_trips_with_html_and_attachment() {
        let draft = SendDraft {
            to: vec![Address::new(Some("Анна"), "anna@example.org")],
            cc: vec![Address::new(None::<String>, "boss@example.org")],
            bcc: vec![Address::new(None::<String>, "secret@example.org")],
            subject: "Отчёт за квартал".into(),
            body_text: "Обычный текст".into(),
            body_html: Some("<p>Обычный <b>текст</b></p>".into()),
            attachments: vec![OutgoingAttachment {
                filename: "отчёт.txt".into(),
                mime: "text/plain".into(),
                data: b"attachment body".to_vec(),
            }],
            in_reply_to: Some("<root@example.org>".into()),
            references: vec!["<root@example.org>".into()],
        };
        let (raw, message_id) = build_outgoing_mime(&sample_from(), &draft).expect("build");
        assert!(message_id.starts_with('<') && message_id.ends_with("@example.org>"));
        let raw_text = String::from_utf8_lossy(&raw);
        assert!(raw_text.contains("Message-ID:"));
        assert!(!raw_text.contains("Bcc"), "bcc must not appear in headers");

        let parsed = parse_message(&raw, false).expect("parse");
        assert_eq!(parsed.subject, "Отчёт за квартал");
        assert_eq!(
            parsed.from.as_ref().map(|a| a.email.as_str()),
            Some("andrey@example.org")
        );
        assert_eq!(parsed.to.len(), 1);
        assert_eq!(parsed.cc.len(), 1);
        assert!(parsed.bcc.is_empty());
        assert_eq!(
            parsed.message_id.as_deref(),
            Some(message_id.trim_matches(['<', '>'])),
            "parsed Message-ID is exposed without angle brackets"
        );
        assert_eq!(parsed.in_reply_to.as_deref(), Some("root@example.org"));
        // mail-parser exposes Message-IDs without angle brackets; threading normalizes both forms.
        assert_eq!(parsed.references, vec!["root@example.org".to_string()]);
        assert!(
            parsed
                .body_text
                .as_deref()
                .expect("text")
                .contains("Обычный текст")
        );
        assert!(
            parsed
                .body_html
                .as_deref()
                .expect("html")
                .contains("<b>текст</b>")
        );
        assert!(parsed.has_attachments);
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].filename, "отчёт.txt");
        assert_eq!(
            parsed.attachments[0].data.as_deref(),
            Some(&b"attachment body"[..])
        );
    }

    #[test]
    fn header_injection_and_bad_addresses_are_rejected() {
        let from = sample_from();
        let mut draft = SendDraft {
            to: vec![Address::new(None::<String>, "anna@example.org")],
            subject: "ok".into(),
            body_text: "hi".into(),
            ..Default::default()
        };
        let (raw1, _) = build_outgoing_mime(&from, &draft).expect("valid");
        assert!(!raw1.is_empty());

        draft.subject = "Тема\r\nBcc: evil@example.org".into();
        assert!(matches!(
            build_outgoing_mime(&from, &draft),
            Err(ProtocolError::Mime(_))
        ));

        draft.subject = "ok".into();
        draft.to = vec![Address::new(
            None::<String>,
            "anna@example.org\r\nBcc: evil@example.org",
        )];
        assert!(build_outgoing_mime(&from, &draft).is_err());

        draft.to = vec![Address::new(Some("Злой\r\nBcc: x"), "anna@example.org")];
        assert!(build_outgoing_mime(&from, &draft).is_err());

        draft.to = vec![Address::new(None::<String>, "not-an-email")];
        assert!(build_outgoing_mime(&from, &draft).is_err());

        draft.to = vec![];
        assert!(build_outgoing_mime(&from, &draft).is_err());

        draft.to = vec![Address::new(None::<String>, "anna@example.org")];
        draft.in_reply_to = Some("<x@y>\r\nX-Evil: 1".into());
        assert!(build_outgoing_mime(&from, &draft).is_err());
    }

    #[test]
    fn message_id_is_unique_between_calls() {
        let from = sample_from();
        let draft = SendDraft {
            to: vec![Address::new(None::<String>, "anna@example.org")],
            subject: "same".into(),
            body_text: "same".into(),
            ..Default::default()
        };
        let (_, first) = build_outgoing_mime(&from, &draft).expect("first");
        std::thread::sleep(std::time::Duration::from_millis(2));
        let (_, second) = build_outgoing_mime(&from, &draft).expect("second");
        assert_ne!(first, second);
    }
}
