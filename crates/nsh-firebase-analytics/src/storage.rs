use std::collections::HashMap;
use std::sync::Mutex;

use nsh_core::{prelude::try_os, storage::Storage};
use nsh_firebase_core::{
    lock,
    logging::{LogLevel, log},
    random_bytes,
};

pub trait KeyValueStorage: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str);
}

#[derive(Default)]
pub struct MemoryStorage(Mutex<HashMap<String, String>>);

impl MemoryStorage {
    pub fn new() -> Self {
        Self::default()
    }
}

impl KeyValueStorage for MemoryStorage {
    fn get(&self, key: &str) -> Option<String> {
        lock(&self.0).get(key).cloned()
    }

    fn set(&self, key: &str, value: &str) {
        lock(&self.0).insert(key.to_owned(), value.to_owned());
    }
}

#[derive(Default)]
pub struct EngineStorage;

impl KeyValueStorage for EngineStorage {
    fn get(&self, key: &str) -> Option<String> {
        try_os().and_then(|_| Storage::get_item(key))
    }

    fn set(&self, key: &str, value: &str) {
        if try_os().is_some()
            && let Err(full) = Storage::set_item(key, value)
        {
            log(LogLevel::Warn, "analytics", &full.to_string());
        }
    }
}

pub const CLIENT_ID_KEY: &str = "nsh.firebase.analytics.client_id";

pub fn ensure_client_id(storage: &dyn KeyValueStorage) -> String {
    if let Some(existing) = storage.get(CLIENT_ID_KEY)
        && !existing.is_empty()
    {
        return existing;
    }
    let id = random_client_id();
    storage.set(CLIENT_ID_KEY, &id);
    id
}

pub fn random_client_id() -> String {
    let mut bytes = [0_u8; 16];
    random_bytes(&mut bytes);
    let bits = u128::from_be_bytes(bytes);
    let version_4 = (bits & !(0xF << 76)) | (4 << 76);
    let id = (version_4 & !(0b11 << 62)) | (0b10 << 62);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        id >> 96,
        (id >> 80) & 0xFFFF,
        (id >> 64) & 0xFFFF,
        (id >> 48) & 0xFFFF,
        id & 0xFFFF_FFFF_FFFF
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_clients_over_one_storage_share_the_client_id() {
        let storage = MemoryStorage::new();
        let first = ensure_client_id(&storage);
        let second = ensure_client_id(&storage);
        assert_eq!(first, second);
    }

    #[test]
    fn fresh_storage_gives_a_fresh_well_shaped_id() {
        let id = ensure_client_id(&MemoryStorage::new());
        let parts: Vec<&str> = id.split('-').collect();
        assert_eq!(
            parts.iter().map(|part| part.len()).collect::<Vec<_>>(),
            vec![8, 4, 4, 4, 12]
        );
        assert!(id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
        assert_eq!(id.as_bytes()[14], b'4');
        assert!(matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        assert_ne!(id, ensure_client_id(&MemoryStorage::new()));
    }
}
