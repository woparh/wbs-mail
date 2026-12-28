//! Android Keystore-backed [`SecretStore`] for the phone build.
//!
//! The Rust engine runs unchanged on Android; only credential persistence differs. Secrets are
//! handed over JNI to `ru.wopblockstudio.mail.SecretStoreBridge`, which encrypts them with a
//! non-exportable AES-256-GCM key in AndroidKeyStore and keeps only IV + ciphertext in private
//! SharedPreferences. The plaintext password/token never touches SQLite, logs or preferences.
//!
//! `ndk-context` is initialized by tao when the Android activity is created, so both the JavaVM
//! and the application `Context` are available to every Tauri worker thread.

use jni::objects::{GlobalRef, JObject, JString, JValue};
use jni::JavaVM;
use std::sync::OnceLock;
use wbs_mail_protocol::{ProtocolError, ProtocolResult, Secret, SecretStore};

const BRIDGE_CLASS: &str = "ru.wopblockstudio.mail.SecretStoreBridge";
const SET_SIGNATURE: &str = "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Z";
const GET_SIGNATURE: &str = "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;";
const DELETE_SIGNATURE: &str = "(Landroid/content/Context;Ljava/lang/String;)V";

/// Credentials encrypted by Android Keystore (AES/GCM) and stored in private SharedPreferences.
#[derive(Debug, Default)]
pub struct AndroidSecretStore;

impl AndroidSecretStore {
    pub fn new() -> Self {
        Self
    }
}

fn secret_error(message: impl Into<String>) -> ProtocolError {
    ProtocolError::Secret(message.into())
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

/// Attaches the current thread to the JVM, finds the cached bridge class and runs `call`.
/// A pending Java exception is always cleared so it cannot poison later JNI calls.
fn with_bridge<T>(
    call: impl FnOnce(&mut jni::JNIEnv<'_>, &JObject<'_>, &GlobalRef) -> jni::errors::Result<T>,
) -> ProtocolResult<T> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|error| secret_error(format!("Android Keystore: JVM недоступна: {error}")))?;
    let mut env = vm.attach_current_thread().map_err(|error| {
        secret_error(format!(
            "Android Keystore: поток не подключён к JVM: {error}"
        ))
    })?;
    // The application Context is a global reference owned by tao for the process lifetime.
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };
    let class = match bridge_class(&mut env, &context) {
        Ok(class) => class,
        Err(error) => {
            let _ = env.exception_clear();
            return Err(secret_error(format!(
                "Android Keystore: мост хранилища недоступен: {error}"
            )));
        }
    };
    match call(&mut env, &context, &class) {
        Ok(value) => Ok(value),
        Err(error) => {
            let _ = env.exception_clear();
            Err(secret_error(format!("Android Keystore: {error}")))
        }
    }
}

impl SecretStore for AndroidSecretStore {
    fn set(&self, key: &str, value: &Secret) -> ProtocolResult<()> {
        let saved = with_bridge(|env, context, class| {
            let jkey = env.new_string(key)?;
            let jvalue = env.new_string(value.expose())?;
            let result = env.call_static_method(
                class,
                "setSecret",
                SET_SIGNATURE,
                &[
                    JValue::Object(context),
                    JValue::Object(&jkey),
                    JValue::Object(&jvalue),
                ],
            )?;
            result.z()
        })?;
        if saved {
            Ok(())
        } else {
            Err(secret_error(
                "Android Keystore не смог сохранить пароль в защищённом хранилище.",
            ))
        }
    }

    fn get(&self, key: &str) -> ProtocolResult<Option<Secret>> {
        with_bridge(|env, context, class| {
            let jkey = env.new_string(key)?;
            let result = env.call_static_method(
                class,
                "getSecret",
                GET_SIGNATURE,
                &[JValue::Object(context), JValue::Object(&jkey)],
            )?;
            let object = result.l()?;
            if object.as_raw().is_null() {
                return Ok(None);
            }
            let text: JString<'_> = object.into();
            let value: String = env.get_string(&text)?.into();
            Ok(Some(Secret::new(value)))
        })
    }

    fn delete(&self, key: &str) -> ProtocolResult<()> {
        with_bridge(|env, context, class| {
            let jkey = env.new_string(key)?;
            env.call_static_method(
                class,
                "deleteSecret",
                DELETE_SIGNATURE,
                &[JValue::Object(context), JValue::Object(&jkey)],
            )?;
            Ok(())
        })
    }
}
