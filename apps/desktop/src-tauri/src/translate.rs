//! Translation of an opened letter through fixed HTTPS providers.
//!
//! The default provider (`google_free`) needs no API key: it asks the public Google Translate
//! endpoint and falls back to MyMemory when that endpoint is unavailable. Users may instead store
//! their own key (Windows Credential Manager / Android Keystore, key [`TRANSLATE_KEY`]) for
//! Google Cloud Translation, Yandex Cloud Translate or DeepL. Keys never leave this module in
//! errors or logs; URLs are fixed HTTPS hosts and redirects are disabled.

use std::time::Duration as StdDuration;

use serde::Serialize;
use serde_json::{json, Value};

/// Secret-store key (in the same `wbs-mail` service as mailbox passwords) for a translation key.
pub const TRANSLATE_KEY: &str = "translate-api-key";
/// Letters longer than this are rejected before any request is made.
pub const MAX_TEXT_CHARS: usize = 30_000;
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const GOOGLE_FREE_MAX_CHARS: usize = 1500;
const MYMEMORY_MAX_BYTES: usize = 450;
const BATCH_MAX_CHARS: usize = 4500;

const GOOGLE_FREE_URL: &str = "https://translate.googleapis.com/translate_a/single";
const MYMEMORY_URL: &str = "https://api.mymemory.translated.net/get";
const GOOGLE_CLOUD_URL: &str = "https://translation.googleapis.com/language/translate/v2";
const YANDEX_CLOUD_URL: &str = "https://translate.api.cloud.yandex.net/translate/v2/translate";
const DEEPL_FREE_URL: &str = "https://api-free.deepl.com/v2/translate";
const DEEPL_PRO_URL: &str = "https://api.deepl.com/v2/translate";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslateProvider {
    GoogleFree,
    GoogleCloud,
    YandexCloud,
    DeepL,
}

impl TranslateProvider {
    pub fn from_pref(pref: Option<&str>) -> Self {
        match pref.unwrap_or("").trim() {
            "google_cloud" => Self::GoogleCloud,
            "yandex_cloud" => Self::YandexCloud,
            "deepl" => Self::DeepL,
            _ => Self::GoogleFree,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::GoogleFree => "google_free",
            Self::GoogleCloud => "google_cloud",
            Self::YandexCloud => "yandex_cloud",
            Self::DeepL => "deepl",
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TranslateResult {
    pub translated: String,
    pub detected: Option<String>,
    pub provider: String,
    pub already_target: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TranslateSettings {
    pub provider: String,
    pub folder_id: Option<String>,
    pub has_key: bool,
}

/// Decodes the few HTML entities returned by Google Cloud Translation (`&#39;`, `&quot;`, …).
pub fn decode_entities(raw: &str) -> String {
    let mut out = raw
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&#X27;", "'")
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    out = out.replace("&amp;", "&");
    out
}

fn unexpected_answer() -> String {
    "Сервис перевода вернул неожиданный ответ. Попробуйте ещё раз.".to_string()
}

fn normalize_lang(raw: Option<&str>) -> Option<String> {
    let value = raw?.trim().to_ascii_lowercase();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// Google Translate public endpoint: `[[["text","source",…],…], null, "en", …]`.
pub fn parse_google_free(raw: &str) -> Result<(String, Option<String>), String> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unexpected_answer())?;
    let segments = value.get(0).and_then(Value::as_array).ok_or_else(unexpected_answer)?;
    let mut text = String::new();
    for segment in segments {
        if let Some(piece) = segment.get(0).and_then(Value::as_str) {
            text.push_str(piece);
        }
    }
    if text.is_empty() && !segments.is_empty() {
        return Err(unexpected_answer());
    }
    let detected = normalize_lang(value.get(2).and_then(Value::as_str));
    Ok((text, detected))
}

/// MyMemory API: `{ "responseData": { "translatedText": "…" }, "responseStatus": 200 }`.
pub fn parse_mymemory(raw: &str) -> Result<(String, Option<String>), String> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unexpected_answer())?;
    let status = value
        .get("responseStatus")
        .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
    if status != Some(200) {
        return Err("Сервис перевода MyMemory не смог перевести письмо. Попробуйте ещё раз.".into());
    }
    let text = value
        .pointer("/responseData/translatedText")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(unexpected_answer)?;
    Ok((text, None))
}

/// Google Cloud Translation v2: `{ "data": { "translations": [ { "translatedText", "detectedSourceLanguage" } ] } }`.
pub fn parse_google_cloud(raw: &str) -> Result<(String, Option<String>), String> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unexpected_answer())?;
    let item = value
        .pointer("/data/translations/0")
        .ok_or_else(unexpected_answer)?;
    let text = item
        .get("translatedText")
        .and_then(Value::as_str)
        .map(decode_entities)
        .ok_or_else(unexpected_answer)?;
    let detected = normalize_lang(item.get("detectedSourceLanguage").and_then(Value::as_str));
    Ok((text, detected))
}

/// Yandex Cloud Translate v2: `{ "translations": [ { "text", "detectedLanguageCode" } ] }`.
pub fn parse_yandex_cloud(raw: &str) -> Result<(String, Option<String>), String> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unexpected_answer())?;
    let item = value
        .pointer("/translations/0")
        .ok_or_else(unexpected_answer)?;
    let text = item
        .get("text")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(unexpected_answer)?;
    let detected = normalize_lang(item.get("detectedLanguageCode").and_then(Value::as_str));
    Ok((text, detected))
}

/// DeepL: `{ "translations": [ { "text", "detected_source_language" } ] }`.
pub fn parse_deepl(raw: &str) -> Result<(String, Option<String>), String> {
    let value: Value = serde_json::from_str(raw).map_err(|_| unexpected_answer())?;
    let item = value
        .pointer("/translations/0")
        .ok_or_else(unexpected_answer)?;
    let text = item
        .get("text")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(unexpected_answer)?;
    let detected = normalize_lang(item.get("detected_source_language").and_then(Value::as_str));
    Ok((text, detected))
}

/// Splits text into pieces of at most `max_chars` characters. Boundaries prefer a blank line,
/// then a line break, then a space, and fall back to a hard cut. Concatenating the pieces gives
/// the original text back (separators stay inside the pieces).
pub fn split_chunks(text: &str, max_chars: usize) -> Vec<String> {
    split_chunks_with(text, max_chars, false)
}

/// Same as [`split_chunks`] but measures UTF-8 bytes (MyMemory rejects `q` over 500 bytes).
pub fn split_chunks_bytes(text: &str, max_bytes: usize) -> Vec<String> {
    split_chunks_with(text, max_bytes, true)
}

fn split_chunks_with(text: &str, max: usize, byte_mode: bool) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < text.len() {
        let rest = &text[start..];
        let mut used = 0usize;
        let mut hard_end = start;
        let mut paragraph = None;
        let mut line = None;
        let mut space = None;
        let mut prev: Option<char> = None;
        for (offset, ch) in rest.char_indices() {
            let size = if byte_mode { ch.len_utf8() } else { 1 };
            if used + size > max {
                break;
            }
            used += size;
            let end = start + offset + ch.len_utf8();
            hard_end = end;
            if ch == '\n' && prev == Some('\n') {
                paragraph = Some(end);
            } else if ch == '\n' {
                line = Some(end);
            } else if ch == ' ' {
                space = Some(end);
            }
            prev = Some(ch);
        }
        if hard_end == start {
            // A single character is larger than the limit (cannot happen with the limits used here,
            // but keeps the loop finite for tiny custom limits).
            hard_end = start + rest.chars().next().map(|c| c.len_utf8()).unwrap_or(rest.len());
        }
        let cut = [paragraph, line, space]
            .into_iter()
            .flatten()
            .find(|pos| *pos > start && *pos <= hard_end)
            .unwrap_or(hard_end);
        chunks.push(text[start..cut].to_string());
        start = cut;
    }
    chunks
}

fn normalize_target(target: &str) -> String {
    let value = target.trim().to_ascii_lowercase();
    if (2..=5).contains(&value.len())
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphabetic() || ch == '-')
    {
        value
    } else {
        "ru".to_string()
    }
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(StdDuration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Не удалось подготовить запрос к сервису перевода.".to_string())
}

fn network_error(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "Сервис перевода не ответил вовремя. Проверьте интернет и попробуйте снова.".into()
    } else {
        "Не удалось связаться с сервисом перевода. Проверьте интернет и попробуйте снова.".into()
    }
}

fn status_error(status: reqwest::StatusCode) -> String {
    match status.as_u16() {
        401 | 403 => "Сервис перевода отклонил ключ. Проверьте ключ в настройках → Почта → Перевод писем.".into(),
        429 => "Сервис перевода ограничил частоту запросов. Попробуйте позже.".into(),
        451 => "Сервис перевода недоступен из вашего региона (код 451). Попробуйте бесплатный Google или VPN.".into(),
        500..=599 => "Сервис перевода временно недоступен. Попробуйте позже.".into(),
        other => format!("Сервис перевода вернул ошибку (код {other})."),
    }
}

async fn read_response_text(response: reqwest::Response) -> Result<String, String> {
    if let Some(length) = response.content_length() {
        if length > MAX_RESPONSE_BYTES as u64 {
            return Err("Сервис перевода вернул слишком большой ответ.".into());
        }
    }
    let status = response.status();
    let bytes = response.bytes().await.map_err(|error| network_error(&error))?;
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err("Сервис перевода вернул слишком большой ответ.".into());
    }
    if !status.is_success() {
        return Err(status_error(status));
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| unexpected_answer())
}

async fn get_text(client: &reqwest::Client, url: reqwest::Url) -> Result<String, String> {
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json, text/plain, */*")
        .send()
        .await
        .map_err(|error| network_error(&error))?;
    read_response_text(response).await
}

async fn post_json(
    client: &reqwest::Client,
    url: &str,
    bearer: Option<(&str, &str)>,
    payload: &Value,
) -> Result<String, String> {
    let body = serde_json::to_vec(payload).map_err(|_| unexpected_answer())?;
    let mut request = client
        .post(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body);
    if let Some((name, value)) = bearer {
        request = request.header(name, value);
    }
    let response = request
        .send()
        .await
        .map_err(|error| network_error(&error))?;
    read_response_text(response).await
}

fn require_key<'a>(key: Option<&'a str>, provider: TranslateProvider) -> Result<&'a str, String> {
    key.map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            let service = match provider {
                TranslateProvider::GoogleCloud => "Google Cloud",
                TranslateProvider::YandexCloud => "Yandex Cloud",
                TranslateProvider::DeepL => "DeepL",
                TranslateProvider::GoogleFree => "Google",
            };
            format!("Ключ {service} не задан. Вставьте ключ в настройках → Почта → Перевод писем.")
        })
}

async fn google_gtx_chunk(
    client: &reqwest::Client,
    chunk: &str,
    target: &str,
    source: Option<&str>,
) -> Result<(String, Option<String>), String> {
    let url = reqwest::Url::parse_with_params(
        GOOGLE_FREE_URL,
        &[
            ("client", "gtx"),
            ("sl", source.unwrap_or("auto")),
            ("tl", target),
            ("dt", "t"),
            ("q", chunk),
        ],
    )
    .map_err(|_| unexpected_answer())?;
    let raw = get_text(client, url).await?;
    parse_google_free(&raw)
}

async fn google_free_translate(
    client: &reqwest::Client,
    text: &str,
    target: &str,
    source: Option<&str>,
) -> Result<TranslateResult, String> {
    let chunks = split_chunks(text, GOOGLE_FREE_MAX_CHARS);
    let mut translated = String::new();
    let mut detected: Option<String> = None;
    let mut google_ok = true;
    for chunk in &chunks {
        if chunk.trim().is_empty() {
            translated.push_str(chunk);
            continue;
        }
        match google_gtx_chunk(client, chunk, target, source).await {
            Ok((piece, lang)) => {
                if detected.is_none() {
                    detected = lang;
                }
                translated.push_str(&piece);
            }
            Err(_) => {
                google_ok = false;
                break;
            }
        }
    }
    if google_ok {
        return Ok(TranslateResult {
            translated,
            detected,
            provider: "google_free".into(),
            already_target: false,
        });
    }

    // Fallback: MyMemory (free, no key). It accepts at most ~500 bytes of `q` per request and
    // rejects the `auto` source language, so the source is explicit (`en` for Latin words).
    let fallback_lang = match fallback_source(text, source, target) {
        FallbackSource::AlreadyTarget => {
            // The script of the text is the target one and there is nothing to translate.
            return Ok(TranslateResult {
                translated: text.to_string(),
                detected: Some(target.to_string()),
                provider: "google_free".into(),
                already_target: false,
            });
        }
        FallbackSource::Unknown => {
            // Neither Latin nor the target script (e.g. Chinese) — guessing a source would either
            // invent a language or return the text unchanged as if it were already translated.
            return Err(
                "Не удалось связаться с сервисом перевода. Проверьте интернет и попробуйте снова."
                    .into(),
            );
        }
        FallbackSource::Lang(lang) => lang,
    };
    let chunks = split_chunks_bytes(text, MYMEMORY_MAX_BYTES);
    let mut translated = String::new();
    for chunk in &chunks {
        if chunk.trim().is_empty() {
            translated.push_str(chunk);
            continue;
        }
        let pair = format!("{fallback_lang}|{target}");
        let url = reqwest::Url::parse_with_params(
            MYMEMORY_URL,
            &[("q", chunk.as_str()), ("langpair", &pair[..])],
        )
        .map_err(|_| unexpected_answer())?;
        let raw = get_text(client, url).await.map_err(|_| {
            "Не удалось связаться с сервисом перевода. Проверьте интернет и попробуйте снова."
                .to_string()
        })?;
        let (piece, _) = parse_mymemory(&raw)?;
        translated.push_str(&piece);
    }
    Ok(mymemory_result(translated, text, target))
}

/// MyMemory cannot report the detected language. When it returned the text unchanged (for
/// example a Russian letter with a Latin brand name), report "already in the target language"
/// instead of showing the same text as a successful translation.
fn mymemory_result(translated: String, source_text: &str, target: &str) -> TranslateResult {
    if same_text(&translated, source_text) {
        TranslateResult {
            translated: String::new(),
            detected: Some(target.to_string()),
            provider: "mymemory".into(),
            already_target: true,
        }
    } else {
        TranslateResult {
            translated,
            detected: None,
            provider: "mymemory".into(),
            already_target: false,
        }
    }
}

async fn google_cloud_translate(
    client: &reqwest::Client,
    key: &str,
    text: &str,
    target: &str,
    source: Option<&str>,
) -> Result<TranslateResult, String> {
    let chunks = split_chunks(text, BATCH_MAX_CHARS);
    let mut translated = String::new();
    let mut detected: Option<String> = None;
    for chunk in &chunks {
        if chunk.trim().is_empty() {
            translated.push_str(chunk);
            continue;
        }
        let url = format!("{GOOGLE_CLOUD_URL}?key={}", urlencode(key));
        let mut payload = json!({ "q": [chunk], "target": target, "format": "text" });
        if let Some(source) = source {
            payload["source"] = json!(source);
        }
        let raw = post_json(client, &url, None, &payload).await?;
        let (piece, lang) = parse_google_cloud(&raw)?;
        if detected.is_none() {
            detected = lang;
        }
        translated.push_str(&piece);
    }
    Ok(TranslateResult {
        translated,
        detected,
        provider: "google_cloud".into(),
        already_target: false,
    })
}

async fn yandex_cloud_translate(
    client: &reqwest::Client,
    key: &str,
    folder_id: &str,
    text: &str,
    target: &str,
    source: Option<&str>,
) -> Result<TranslateResult, String> {
    if folder_id.trim().is_empty() {
        return Err(
            "Каталог (folder_id) Yandex Cloud не указан. Укажите его в настройках → Почта → Перевод писем."
                .into(),
        );
    }
    let auth = format!("Api-Key {}", key.trim());
    let chunks = split_chunks(text, BATCH_MAX_CHARS);
    let mut translated = String::new();
    let mut detected: Option<String> = None;
    for chunk in &chunks {
        if chunk.trim().is_empty() {
            translated.push_str(chunk);
            continue;
        }
        let mut payload = json!({
            "folderId": folder_id.trim(),
            "texts": [chunk],
            "targetLanguageCode": target,
        });
        if let Some(source) = source {
            payload["sourceLanguageCode"] = json!(source);
        }
        let raw = post_json(client, YANDEX_CLOUD_URL, Some(("Authorization", &auth)), &payload).await?;
        let (piece, lang) = parse_yandex_cloud(&raw)?;
        if detected.is_none() {
            detected = lang;
        }
        translated.push_str(&piece);
    }
    Ok(TranslateResult {
        translated,
        detected,
        provider: "yandex_cloud".into(),
        already_target: false,
    })
}

async fn deepl_translate(
    client: &reqwest::Client,
    key: &str,
    text: &str,
    target: &str,
    source: Option<&str>,
) -> Result<TranslateResult, String> {
    let url = if key.trim().ends_with(":fx") {
        DEEPL_FREE_URL
    } else {
        DEEPL_PRO_URL
    };
    let auth = format!("DeepL-Auth-Key {}", key.trim());
    let chunks = split_chunks(text, BATCH_MAX_CHARS);
    let mut translated = String::new();
    let mut detected: Option<String> = None;
    for chunk in &chunks {
        if chunk.trim().is_empty() {
            translated.push_str(chunk);
            continue;
        }
        let mut payload = json!({ "text": [chunk], "target_lang": target.to_ascii_uppercase() });
        if let Some(source) = source {
            payload["source_lang"] = json!(source.to_ascii_uppercase());
        }
        let raw = post_json(client, url, Some(("Authorization", &auth)), &payload).await?;
        let (piece, lang) = parse_deepl(&raw)?;
        if detected.is_none() {
            detected = lang;
        }
        translated.push_str(&piece);
    }
    Ok(TranslateResult {
        translated,
        detected,
        provider: "deepl".into(),
        already_target: false,
    })
}

fn urlencode(value: &str) -> String {
    let mut url = reqwest::Url::parse("https://example.invalid/").expect("static URL");
    url.query_pairs_mut().append_pair("v", value);
    url.query()
        .and_then(|query| query.strip_prefix("v="))
        .unwrap_or_default()
        .to_string()
}

/// Collapses whitespace: a translator that only reformatted the same text did not translate it.
fn normalize_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn same_text(left: &str, right: &str) -> bool {
    normalize_ws(left) == normalize_ws(right)
}

/// True when `text` contains a mostly-Latin word worth translating. URLs, `mailto:` links and
/// e-mail addresses are ignored: mixed letters (a Russian service wrapper around an English
/// message) need a second pass, but links alone must not make a Russian letter look foreign.
pub fn has_latin_words(text: &str) -> bool {
    text.split_whitespace().any(|raw| {
        let token = raw.trim_matches(|ch: char| !ch.is_alphanumeric());
        if token.is_empty()
            || token.contains("://")
            || token.contains('@')
            || token.starts_with("www.")
        {
            return false;
        }
        let latin = token.chars().filter(|ch| ch.is_ascii_alphabetic()).count();
        let cyrillic = token
            .chars()
            .filter(|ch| ('\u{0400}'..='\u{04FF}').contains(ch))
            .count();
        latin >= 2 && latin >= cyrillic
    })
}

/// A letter is "already in the target language" only when the provider detected the target
/// language AND returned the text unchanged. A provider may detect Russian on a mixed letter and
/// leave its English lines intact — that is not a translation.
fn is_already_target(result: &TranslateResult, source_text: &str, target: &str) -> bool {
    result.detected.as_deref() == Some(target) && same_text(&result.translated, source_text)
}

/// True when the majority script of `text` matches the writing system of `target` (Cyrillic for
/// Russian/Ukrainian/…, Latin otherwise). Used only to recognise "nothing to translate" when the
/// main provider is unavailable; an unknown script (Chinese, Arabic, …) must not be called Russian.
fn script_matches_target(text: &str, target: &str) -> bool {
    let mut cyrillic = 0usize;
    let mut latin = 0usize;
    let mut other = 0usize;
    for ch in text.chars() {
        if ('\u{0400}'..='\u{04FF}').contains(&ch) {
            cyrillic += 1;
        } else if ch.is_ascii_alphabetic() {
            latin += 1;
        } else if ch.is_alphabetic() {
            other += 1;
        }
    }
    let base = target.split('-').next().unwrap_or(target);
    let target_is_cyrillic = matches!(
        base,
        "ru" | "uk" | "bg" | "be" | "sr" | "mk" | "kk" | "ky" | "tg" | "mn"
    );
    if target_is_cyrillic {
        cyrillic > 0 && cyrillic >= latin && cyrillic >= other
    } else {
        latin > 0 && latin >= cyrillic && latin >= other
    }
}

/// What source language the MyMemory fallback can use without guessing wrongly.
enum FallbackSource {
    /// Explicit source language for `langpair`.
    Lang(String),
    /// The text is already in the target script and needs no translation.
    AlreadyTarget,
    /// The script is neither Latin nor the target one — guessing a source is not safe.
    Unknown,
}

/// Source language for the MyMemory fallback, which rejects `auto`. Latin words (an English
/// message inside a Russian wrapper, an English letter) are sent as `en`; a letter in the target
/// script is reported as already translated; any other script is left to an honest network error.
fn fallback_source(text: &str, source: Option<&str>, target: &str) -> FallbackSource {
    if let Some(source) = source {
        return FallbackSource::Lang(source.to_string());
    }
    if has_latin_words(text) {
        return FallbackSource::Lang("en".to_string());
    }
    if script_matches_target(text, target) {
        FallbackSource::AlreadyTarget
    } else {
        FallbackSource::Unknown
    }
}

async fn translate_once(
    client: &reqwest::Client,
    provider: TranslateProvider,
    key: Option<&str>,
    folder_id: Option<&str>,
    text: &str,
    target: &str,
    source: Option<&str>,
) -> Result<TranslateResult, String> {
    match provider {
        TranslateProvider::GoogleFree => google_free_translate(client, text, target, source).await,
        TranslateProvider::GoogleCloud => {
            let key = require_key(key, provider)?;
            google_cloud_translate(client, key, text, target, source).await
        }
        TranslateProvider::YandexCloud => {
            let key = require_key(key, provider)?;
            yandex_cloud_translate(client, key, folder_id.unwrap_or(""), text, target, source).await
        }
        TranslateProvider::DeepL => {
            let key = require_key(key, provider)?;
            deepl_translate(client, key, text, target, source).await
        }
    }
}

/// Translates `text` with the selected provider. The text is trimmed; an empty text, a text over
/// [`MAX_TEXT_CHARS`] characters and missing keys are rejected before any network request.
pub async fn translate_with(
    provider: TranslateProvider,
    key: Option<&str>,
    folder_id: Option<&str>,
    text: &str,
    target: &str,
) -> Result<TranslateResult, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Нечего переводить: письмо пустое.".into());
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err("Письмо слишком длинное для перевода (больше 30 000 символов).".into());
    }
    let target = normalize_target(target);
    let client = http_client()?;
    let mut result = translate_once(&client, provider, key, folder_id, text, &target, None).await?;
    if is_already_target(&result, text, &target) {
        // The provider saw the whole letter as Russian and changed nothing. If it still has
        // Latin words (an English message inside a Russian service wrapper), retry once with an
        // explicit source language so those lines are translated instead of declaring the whole
        // letter Russian.
        if has_latin_words(text) {
            if let Ok(retry) =
                translate_once(&client, provider, key, folder_id, text, &target, Some("en")).await
            {
                if !same_text(&retry.translated, text) {
                    return Ok(retry);
                }
            }
        }
        result.already_target = true;
        result.translated.clear();
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_free_parses_multiline_answer() {
        let raw = r#"[[["привет","hello",null,null,10],["\nмир","\nworld",null,null,10]],null,"en",null,null,null,1]"#;
        let (text, detected) = parse_google_free(raw).expect("google answer");
        assert_eq!(text, "привет\nмир");
        assert_eq!(detected.as_deref(), Some("en"));
        let single = r#"[[["привет","hello",null,null,10]],null,"en",null,null,null,1,[],[["en"],null,[1],["en"]]]"#;
        assert_eq!(parse_google_free(single).unwrap().0, "привет");
        assert!(parse_google_free("not json").is_err());
        assert!(parse_google_free("{}").is_err());
    }

    #[test]
    fn mymemory_parses_unicode_escape() {
        let raw = r#"{"responseData":{"translatedText":"\u0410\u043b\u043b\u043e","match":1},"quotaFinished":false,"responseStatus":200}"#;
        let (text, detected) = parse_mymemory(raw).expect("mymemory answer");
        assert_eq!(text, "Алло");
        assert_eq!(detected, None);
        let quota = r#"{"responseData":{"translatedText":"MYMEMORY WARNING"},"responseStatus":429}"#;
        assert!(parse_mymemory(quota).is_err());
    }

    #[test]
    fn google_cloud_decodes_entities() {
        let raw = r#"{"data":{"translations":[{"translatedText":"It&#39;s &quot;done&quot; &amp; &lt;ok&gt;","detectedSourceLanguage":"en"}]}}"#;
        let (text, detected) = parse_google_cloud(raw).expect("google cloud answer");
        assert_eq!(text, "It's \"done\" & <ok>");
        assert_eq!(detected.as_deref(), Some("en"));
        assert!(parse_google_cloud("{}").is_err());
    }

    #[test]
    fn yandex_cloud_parses_text_and_lang() {
        let raw = r#"{"translations":[{"text":"Привет","detectedLanguageCode":"en"}]}"#;
        let (text, detected) = parse_yandex_cloud(raw).expect("yandex answer");
        assert_eq!(text, "Привет");
        assert_eq!(detected.as_deref(), Some("en"));
        assert!(parse_yandex_cloud(r#"{"translations":[]}"#).is_err());
    }

    #[test]
    fn deepl_parses_text_and_lang() {
        let raw = r#"{"translations":[{"detected_source_language":"EN","text":"Привет"}]}"#;
        let (text, detected) = parse_deepl(raw).expect("deepl answer");
        assert_eq!(text, "Привет");
        assert_eq!(detected.as_deref(), Some("en"));
        assert!(parse_deepl("[]").is_err());
    }

    #[test]
    fn split_chunks_keeps_paragraphs() {
        let text = "Первый абзац.\n\nВторой абзац чуть длиннее.\n\nТретий.";
        let chunks = split_chunks(text, 40);
        assert!(chunks.len() >= 2);
        assert_eq!(chunks.concat(), text);
        assert!(chunks.iter().all(|chunk| chunk.chars().count() <= 40));
        for chunk in &chunks {
            assert!(chunk.ends_with("\n\n") || chunk == chunks.last().unwrap());
        }
        assert_eq!(split_chunks("", 10), Vec::<String>::new());
        assert_eq!(split_chunks("short", 10), vec!["short".to_string()]);
    }

    #[test]
    fn split_chunks_hard_cuts_long_paragraph() {
        let text = "а".repeat(100);
        let chunks = split_chunks(&text, 30);
        assert_eq!(chunks.len(), 4);
        assert_eq!(chunks.concat(), text);
        assert!(chunks.iter().all(|chunk| chunk.chars().count() <= 30));
    }

    #[test]
    fn split_chunks_bytes_respects_utf8_limit() {
        let text = "Привет, мир! Это тестовое письмо на русском языке.".repeat(3);
        let chunks = split_chunks_bytes(&text, 50);
        assert_eq!(chunks.concat(), text);
        assert!(chunks.iter().all(|chunk| chunk.len() <= 50));
        assert!(chunks.iter().all(|chunk| std::str::from_utf8(chunk.as_bytes()).is_ok()));
    }

    #[test]
    fn provider_from_pref_defaults_to_google_free() {
        assert_eq!(TranslateProvider::from_pref(None), TranslateProvider::GoogleFree);
        assert_eq!(TranslateProvider::from_pref(Some("unknown")), TranslateProvider::GoogleFree);
        assert_eq!(TranslateProvider::from_pref(Some("deepl")), TranslateProvider::DeepL);
        assert_eq!(TranslateProvider::from_pref(Some("google_cloud")), TranslateProvider::GoogleCloud);
        assert_eq!(TranslateProvider::from_pref(Some("yandex_cloud")), TranslateProvider::YandexCloud);
        assert_eq!(TranslateProvider::DeepL.id(), "deepl");
    }

    #[test]
    fn normalize_target_accepts_language_tags_and_falls_back_to_ru() {
        assert_eq!(normalize_target("EN"), "en");
        assert_eq!(normalize_target("pt-BR"), "pt-br");
        assert_eq!(normalize_target(""), "ru");
        assert_eq!(normalize_target("ru; drop table"), "ru");
    }

    #[tokio::test]
    async fn translate_with_rejects_empty_and_too_long_text_before_network() {
        let empty = translate_with(TranslateProvider::GoogleFree, None, None, "   ", "ru").await;
        assert!(empty.unwrap_err().contains("пустое"));
        let long = "x".repeat(MAX_TEXT_CHARS + 1);
        let too_long = translate_with(TranslateProvider::GoogleFree, None, None, &long, "ru").await;
        assert!(too_long.unwrap_err().contains("слишком длинное"));
    }

    #[tokio::test]
    async fn keyed_providers_require_a_key_before_network() {
        for provider in [
            TranslateProvider::GoogleCloud,
            TranslateProvider::YandexCloud,
            TranslateProvider::DeepL,
        ] {
            let error = translate_with(provider, None, None, "hello", "ru")
                .await
                .unwrap_err();
            assert!(error.contains("не задан"), "{error}");
            let blank = translate_with(provider, Some("   "), None, "hello", "ru")
                .await
                .unwrap_err();
            assert!(blank.contains("не задан"), "{blank}");
        }
        let no_folder = translate_with(TranslateProvider::YandexCloud, Some("fake-key"), None, "hello", "ru")
            .await
            .unwrap_err();
        assert!(no_folder.contains("folder_id"), "{no_folder}");
    }

    #[test]
    fn urlencode_encodes_key_safely() {
        assert_eq!(urlencode("a b&c=d"), "a+b%26c%3Dd");
    }

    #[test]
    fn decode_entities_handles_ampersand_last() {
        assert_eq!(decode_entities("&amp;lt;"), "&lt;");
        assert_eq!(decode_entities("5 &lt; 6 &amp;&amp; 7 &gt; 6"), "5 < 6 && 7 > 6");
    }

    #[test]
    fn latin_words_find_foreign_text_but_ignore_links() {
        assert!(has_latin_words("Hello http://wopblockstudio.ru/fekal0911 Admin"));
        assert!(has_latin_words("Hi http://example.test/x Owner"));
        assert!(has_latin_words("Сообщение пользователя\nHi there"));
        assert!(has_latin_words("WBS Mail"));
        assert!(!has_latin_words("http://wopblockstudio.ru/fekal0911"));
        assert!(!has_latin_words("user@example.test mailto:user@example.test"));
        assert!(!has_latin_words("Обращение в поддержку: Общий вопрос"));
        assert!(!has_latin_words("Привет, «WBS»-почта уже тут"));
    }

    #[test]
    fn same_text_ignores_only_whitespace_changes() {
        assert!(same_text("Привет,\n\n мир!", "  Привет, мир! "));
        assert!(!same_text("Hello", "Привет"));
        assert!(!same_text("Hello http://a.test", "Привет http://a.test"));
    }

    #[test]
    fn fallback_source_never_sends_auto_to_mymemory() {
        let lang = |result: FallbackSource| match result {
            FallbackSource::Lang(value) => Some(value),
            FallbackSource::AlreadyTarget => Some("<already>".to_string()),
            FallbackSource::Unknown => None,
        };
        assert_eq!(lang(fallback_source("Hello world", None, "ru")).as_deref(), Some("en"));
        assert_eq!(
            lang(fallback_source("Привет, мир", None, "ru")).as_deref(),
            Some("<already>")
        );
        // A Russian letter with a Latin abbreviation is sent as English, not declared already.
        assert_eq!(lang(fallback_source("Привет, PDF!", None, "ru")).as_deref(), Some("en"));
        // Chinese is neither Latin nor Cyrillic: no guessed language and no fake "already".
        assert_eq!(lang(fallback_source("你好世界", None, "ru")), None);
        assert_eq!(lang(fallback_source("Привет, мир", Some("uk"), "ru")).as_deref(), Some("uk"));
        assert!(has_latin_words("Hello http://example.test/x Owner"));
    }

    #[test]
    fn script_matches_target_checks_the_writing_system() {
        assert!(script_matches_target("Привет, Андрей! Это письмо.", "ru"));
        assert!(script_matches_target("Привет, PDF и WBS", "ru"));
        assert!(script_matches_target("Hello world", "en"));
        assert!(!script_matches_target("Hello world", "ru"));
        assert!(!script_matches_target("你好世界", "ru"));
        assert!(!script_matches_target("", "ru"));
    }

    #[test]
    fn mymemory_unchanged_text_is_reported_as_already_target() {
        let same = mymemory_result("Привет, PDF".into(), "Привет,  PDF", "ru");
        assert!(same.already_target);
        assert!(same.translated.is_empty());
        let changed = mymemory_result("Привет, мир".into(), "Hello world", "ru");
        assert!(!changed.already_target);
        assert_eq!(changed.translated, "Привет, мир");
        assert_eq!(changed.provider, "mymemory");
    }

    #[test]
    fn already_target_requires_detected_target_and_unchanged_text() {
        let unchanged = TranslateResult {
            translated: "Привет, мир!".into(),
            detected: Some("ru".into()),
            provider: "google_free".into(),
            already_target: false,
        };
        assert!(is_already_target(&unchanged, "Привет,  мир!", "ru"));
        // Mixed letter detected as Russian, but the provider did translate something.
        let changed = TranslateResult {
            translated: "Привет http://a.test Админ".into(),
            detected: Some("ru".into()),
            provider: "google_free".into(),
            already_target: false,
        };
        assert!(!is_already_target(&changed, "Hello http://a.test Admin", "ru"));
        // English letter: detected is not the target.
        let english = TranslateResult {
            translated: "Привет".into(),
            detected: Some("en".into()),
            provider: "google_free".into(),
            already_target: false,
        };
        assert!(!is_already_target(&english, "Hello", "ru"));
        // MyMemory does not report the detected language at all.
        let no_lang = TranslateResult {
            translated: "Привет".into(),
            detected: None,
            provider: "mymemory".into(),
            already_target: false,
        };
        assert!(!is_already_target(&no_lang, "Привет", "ru"));
    }
}
