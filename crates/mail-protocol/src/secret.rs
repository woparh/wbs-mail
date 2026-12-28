//! Secret handling: values that never leak through `Debug`/`Display` and are zeroized on drop,
//! plus a pluggable store for account credentials.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use zeroize::Zeroize;

use crate::error::{ProtocolError, ProtocolResult};

/// A password, app password or OAuth token.
///
/// - `Debug` and `Display` print `***`.
/// - Memory is wiped on drop.
/// - Serialization is intentionally not implemented; use [`Secret::expose`] explicitly.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Explicit access to the protected value. Use only at the protocol boundary.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Key under which an account's password/token bundle is stored in a [`SecretStore`].
pub fn account_secret_key(account_id: &str) -> String {
    format!("account:{account_id}:secret")
}

/// Storage for credentials, keyed by account id.
///
/// Real implementations: [`MemorySecretStore`] (tests/demo), `KeyringSecretStore`
/// (Windows Credential Manager, behind the `keyring` feature) and platform stores in
/// the app layer (Android Keystore).
pub trait SecretStore: Send + Sync {
    fn set(&self, key: &str, value: &Secret) -> ProtocolResult<()>;
    fn get(&self, key: &str) -> ProtocolResult<Option<Secret>>;
    fn delete(&self, key: &str) -> ProtocolResult<()>;
}

/// In-memory store. Secrets live only for the lifetime of the process.
#[derive(Default)]
pub struct MemorySecretStore {
    entries: Mutex<HashMap<String, Secret>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> ProtocolResult<std::sync::MutexGuard<'_, HashMap<String, Secret>>> {
        self.entries
            .lock()
            .map_err(|_| ProtocolError::Secret("secret store lock poisoned".into()))
    }
}

impl fmt::Debug for MemorySecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MemorySecretStore(***)")
    }
}

impl SecretStore for MemorySecretStore {
    fn set(&self, key: &str, value: &Secret) -> ProtocolResult<()> {
        self.lock()?.insert(key.to_string(), value.clone());
        Ok(())
    }

    fn get(&self, key: &str) -> ProtocolResult<Option<Secret>> {
        Ok(self.lock()?.get(key).cloned())
    }

    fn delete(&self, key: &str) -> ProtocolResult<()> {
        self.lock()?.remove(key);
        Ok(())
    }
}

/// Alias for a shared store handle used by the engine.
pub type SharedSecretStore = Arc<dyn SecretStore>;

/// Windows Credential Manager backed store.
///
/// Enabled only with the `keyring` feature. The service name defaults to `wbs-mail`;
/// callers should use one stable service per app installation.
#[cfg(all(feature = "keyring", windows))]
pub struct KeyringSecretStore {
    service: String,
}

#[cfg(all(feature = "keyring", windows))]
impl KeyringSecretStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, key: &str) -> ProtocolResult<keyring::Entry> {
        keyring::Entry::new(&self.service, key)
            .map_err(|e| ProtocolError::Secret(format!("keyring entry: {e}")))
    }
}

#[cfg(all(feature = "keyring", windows))]
impl SecretStore for KeyringSecretStore {
    fn set(&self, key: &str, value: &Secret) -> ProtocolResult<()> {
        self.entry(key)?
            .set_password(value.expose())
            .map_err(|e| ProtocolError::Secret(format!("keyring set: {e}")))
    }

    fn get(&self, key: &str) -> ProtocolResult<Option<Secret>> {
        match self.entry(key)?.get_password() {
            Ok(value) => Ok(Some(Secret::new(value))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(ProtocolError::Secret(format!("keyring get: {e}"))),
        }
    }

    fn delete(&self, key: &str) -> ProtocolResult<()> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(ProtocolError::Secret(format!("keyring delete: {e}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_redacts_debug_and_display() {
        let secret = Secret::new("hunter2");
        assert_eq!(format!("{secret:?}"), "Secret(***)");
        assert_eq!(format!("{secret}"), "***");
        assert_eq!(secret.expose(), "hunter2");
        assert!(!format!("{secret:?}").contains("hunter2"));
    }

    #[test]
    fn memory_store_round_trip() {
        let store = MemorySecretStore::new();
        let key = account_secret_key("acc-1");
        assert!(store.get(&key).expect("get").is_none());
        store.set(&key, &Secret::new("pw")).expect("set");
        assert_eq!(
            store.get(&key).expect("get").expect("present").expose(),
            "pw"
        );
        store.delete(&key).expect("delete");
        assert!(store.get(&key).expect("get").is_none());
    }
}
