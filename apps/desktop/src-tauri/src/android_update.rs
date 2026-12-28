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
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::OnceLock;

const BRIDGE_CLASS: &str = "ru.wopblockstudio.mail.ApkUpdateBridge";
const INSTALL_SIGNATURE: &str = "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;";
const CURRENT_APK_SIGNATURE: &str = "(Landroid/content/Context;)Ljava/lang/String;";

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
    /// Optional bsdiff patch from the immediately previous version. When present and the
    /// installed version matches `from`, the app downloads the small patch and rebuilds the
    /// full APK locally (the result is still verified against `sha256` above). Any failure
    /// falls back to the regular full-APK download.
    #[serde(default)]
    pub patch: Option<AndroidPatch>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AndroidPatch {
    pub from: String,
    pub url: String,
    #[serde(default)]
    pub size: Option<u64>,
}

/// Applies a bsdiff 4.x patch (`qbsdiff`) to `base_path` and writes the reconstructed APK to
/// `out_path`. Returns the target size reported by the patch header.
pub fn apply_bsdiff_patch(
    base_path: &Path,
    patch_path: &Path,
    out_path: &Path,
) -> Result<u64, String> {
    let base = std::fs::read(base_path).map_err(|error| format!("Не удалось прочитать APK: {error}"))?;
    let patch = std::fs::read(patch_path).map_err(|error| format!("Не удалось прочитать патч: {error}"))?;
    let patcher = qbsdiff::Bspatch::new(&patch).map_err(|error| format!("Некорректный патч: {error}"))?;
    let hint = patcher.hint_target_size();
    let file = std::fs::File::create(out_path).map_err(|error| format!("Не удалось создать APK: {error}"))?;
    let mut writer = BufWriter::new(file);
    patcher
        .apply(&base, &mut writer)
        .map_err(|error| format!("Не удалось применить патч: {error}"))?;
    writer.flush().map_err(|error| format!("Не удалось записать APK: {error}"))?;
    Ok(hint)
}

/// Removes downloaded update APKs, `.part` files and patches from the cache directory.
/// Keeps the file named `keep` (if given). Never fails: a leftover file is not an error.
pub fn cleanup_update_cache(dir: &Path, keep: Option<&str>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !name.starts_with("wbs-mail-") {
            continue;
        }
        let is_update_file = name.ends_with(".apk")
            || name.ends_with(".apk.part")
            || name.ends_with(".patch")
            || name.ends_with(".patch.part");
        if is_update_file && keep != Some(name.as_str()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Path of the installed APK (`ApkUpdateBridge.currentApkPath`), used as the base for a patch.
pub fn current_apk_path() -> Result<String, String> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|error| format!("JVM недоступна: {error}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|error| format!("поток не подключён к JVM: {error}"))?;
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };
    let result = (|| -> jni::errors::Result<String> {
        let class = bridge_class(&mut env, &context)?;
        let value = env.call_static_method(
            &class,
            "currentApkPath",
            CURRENT_APK_SIGNATURE,
            &[JValue::Object(&context)],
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
        Ok(path) if !path.is_empty() && Path::new(&path).is_file() => Ok(path),
        Ok(_) => Err("Путь к установленному APK недоступен".into()),
        Err(error) => {
            if matches!(error, jni::errors::Error::JavaException) {
                let _ = env.exception_describe();
            }
            let _ = env.exception_clear();
            Err(format!("Не удалось получить путь к APK: {error}"))
        }
    }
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
                let _ = env.exception_describe();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("wbs-mail-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn bsdiff_patch_rebuilds_the_target_file() {
        let dir = temp_dir("bsdiff");
        let mut base = Vec::with_capacity(300_000);
        let mut target = Vec::with_capacity(300_000);
        for index in 0u32..75_000 {
            let word = index.wrapping_mul(2_654_435_761);
            base.extend_from_slice(&word.to_le_bytes());
            // Most of the file stays identical, with a few changed regions and shifted blocks.
            target.extend_from_slice(&word.wrapping_add((index / 9_000) as u32).to_le_bytes());
        }
        let mut patch = Vec::new();
        qbsdiff::Bsdiff::new(&base, &target).compare(&mut patch).unwrap();
        assert!(patch.len() < base.len() / 4, "patch should be small: {}", patch.len());
        let base_path = dir.join("base.bin");
        let patch_path = dir.join("change.patch");
        let out_path = dir.join("out.bin");
        std::fs::write(&base_path, &base).unwrap();
        std::fs::write(&patch_path, &patch).unwrap();
        let hint = apply_bsdiff_patch(&base_path, &patch_path, &out_path).unwrap();
        assert_eq!(hint, target.len() as u64);
        assert_eq!(std::fs::read(&out_path).unwrap(), target);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_bsdiff_patch_rejects_a_broken_patch() {
        let dir = temp_dir("bsdiff-broken");
        let base_path = dir.join("base.bin");
        let patch_path = dir.join("broken.patch");
        let out_path = dir.join("out.bin");
        std::fs::write(&base_path, b"installed apk bytes").unwrap();
        std::fs::write(&patch_path, b"not a bsdiff patch").unwrap();
        assert!(apply_bsdiff_patch(&base_path, &patch_path, &out_path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleanup_update_cache_removes_only_update_files() {
        let dir = temp_dir("cleanup");
        for name in [
            "wbs-mail-0.1.8.apk",
            "wbs-mail-0.1.9.apk.part",
            "wbs-mail-0.2.1.patch",
            "wbs-mail-0.2.1.patch.part",
        ] {
            std::fs::write(dir.join(name), b"old").unwrap();
        }
        std::fs::write(dir.join("notes.txt"), b"keep me").unwrap();
        cleanup_update_cache(&dir, None);
        assert!(!dir.join("wbs-mail-0.1.8.apk").exists());
        assert!(!dir.join("wbs-mail-0.1.9.apk.part").exists());
        assert!(!dir.join("wbs-mail-0.2.1.patch").exists());
        assert!(!dir.join("wbs-mail-0.2.1.patch.part").exists());
        assert!(dir.join("notes.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
