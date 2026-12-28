//! Android self-update support for WBS Mail.
//!
//! The official Tauri updater does not support Android, so the phone build uses its own
//! GitHub-hosted manifest (`android.json` in the latest release) and hands the downloaded,
//! checksum-verified APK to the system package installer through `ApkUpdateBridge.kt`.
//! The system installer always asks the user to confirm (and once to allow installs from
//! WBS Mail); after that the app is replaced in place and its data is preserved.

use jni::objects::{GlobalRef, JObject, JString, JValue};
use jni::JavaVM;
use serde::Deserialize;
use std::sync::OnceLock;

const BRIDGE_CLASS: &str = "ru.wopblockstudio.mail.ApkUpdateBridge";
const INSTALL_SIGNATURE: &str = "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;";

/// Published next to the Windows `latest.json` in every GitHub Release.
const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/woparh/wbs-mail/releases/latest/download/android.json";
/// Test builds may point at a local stand (`http://10.0.2.2:8765/android.json`) by setting
/// `WBS_MAIL_ANDROID_MANIFEST_URL` at compile time. Release builds never set it.
const TEST_MANIFEST_URL: Option<&str> = option_env!("WBS_MAIL_ANDROID_MANIFEST_URL");

pub fn manifest_url() -> &'static str {
    match TEST_MANIFEST_URL {
        Some(url) => url,
        None => DEFAULT_MANIFEST_URL,
    }
}

/// `android.json` from the latest GitHub Release.
#[derive(Debug, Clone, Deserialize)]
pub struct AndroidUpdateManifest {
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    pub url: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub sha256: Option<String>,
}

/// Compares dotted versions (`0.1.7` > `0.1.6`); pre-release suffixes are ignored.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (version_tuple(latest), version_tuple(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

pub fn version_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw.trim().trim_start_matches('v');
    let core = clean.split(['-', '+']).next().unwrap_or(clean);
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// Only official WBS Mail release assets are accepted. A test build with an overridden
/// manifest may also download from the local stand (the Android emulator host alias or
/// loopback), never from an arbitrary host.
pub fn validate_apk_url(url: &str) -> Result<(), String> {
    let url = url.trim();
    if url.starts_with("https://github.com/woparh/wbs-mail/releases/download/") {
        return Ok(());
    }
    if TEST_MANIFEST_URL.is_some()
        && (url.starts_with("http://10.0.2.2:")
            || url.starts_with("http://127.0.0.1:")
            || url.starts_with("http://localhost:"))
    {
        return Ok(());
    }
    Err("Манифест обновления ссылается на недопустимый адрес загрузки.".into())
}

pub fn valid_sha256(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Hands the downloaded APK to the system package installer through the Kotlin bridge.
///
/// Returns `"installer"` (the system installer was opened), `"settings"` (the install-permission
/// screen was opened; the activity resumes the installer when the user returns), or an error.
pub fn install_apk(path: &str) -> Result<String, String> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|error| format!("Установщик Android: JVM недоступна: {error}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|error| format!("Установщик Android: поток не подключён к JVM: {error}"))?;
    // The application Context is a global reference owned by tao for the process lifetime.
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };
    let result = (|| -> jni::errors::Result<String> {
        let class = bridge_class(&mut env, &context)?;
        let jpath = env.new_string(path)?;
        let value = env.call_static_method(
            &class,
            "install",
            INSTALL_SIGNATURE,
            &[JValue::Object(&context), JValue::Object(&jpath)],
        )?;
        let object = value.l()?;
        if object.as_raw().is_null() {
            return Ok(String::new());
        }
        let text: JString<'_> = object.into();
        let out: String = env.get_string(&text)?.into();
        Ok(out)
    })();
    match result {
        Ok(status) if status == "installer" || status == "settings" => Ok(status),
        Ok(status) => {
            let _ = env.exception_clear();
            Err(if status.is_empty() {
                "Не удалось открыть системный установщик Android.".into()
            } else {
                status
            })
        }
        Err(error) => {
            // Write the Java stack trace to logcat before clearing it: a bare "Java exception
            // was thrown" is impossible to diagnose on a real phone.
            if matches!(error, jni::errors::Error::JavaException) {
                env.exception_describe();
            }
            let _ = env.exception_clear();
            Err(format!(
                "Не удалось открыть системный установщик Android: {error}"
            ))
        }
    }
}

/// Resolves the Kotlin bridge class through the application's class loader. `FindClass` from a
/// native worker thread cannot see app classes on Android; `Context.getClassLoader()` can, and
/// the resulting `Class` is cached as a global reference.
fn bridge_class(
    env: &mut jni::JNIEnv<'_>,
    context: &JObject<'_>,
) -> jni::errors::Result<GlobalRef> {
    static CLASS: OnceLock<GlobalRef> = OnceLock::new();
    if let Some(class) = CLASS.get() {
        return Ok(class.clone());
    }
    let loader = env
        .call_method(context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let name = env.new_string(BRIDGE_CLASS)?;
    let local_class = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?;
    let global = env.new_global_ref(local_class)?;
    Ok(CLASS.get_or_init(|| global).clone())
}
