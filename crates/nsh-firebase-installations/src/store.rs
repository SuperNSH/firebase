use std::collections::BTreeMap;
use std::sync::Mutex;

use nsh_core::prelude::try_os;
use nsh_core::storage::Storage;
use nsh_firebase_core::logging::{LogLevel, log};
use serde_json::json;

use crate::sync::lock;

pub trait KeyValueStore: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: String);
    fn remove(&self, key: &str);
}

#[derive(Default)]
pub struct MemoryStore {
    entries: Mutex<BTreeMap<String, String>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn seeded(entries: impl IntoIterator<Item = (String, String)>) -> Self {
        Self {
            entries: Mutex::new(entries.into_iter().collect()),
        }
    }
}

impl KeyValueStore for MemoryStore {
    fn get(&self, key: &str) -> Option<String> {
        lock(&self.entries).get(key).cloned()
    }

    fn set(&self, key: &str, value: String) {
        lock(&self.entries).insert(key.to_owned(), value);
    }

    fn remove(&self, key: &str) {
        lock(&self.entries).remove(key);
    }
}

pub struct EngineStore;

impl KeyValueStore for EngineStore {
    fn get(&self, key: &str) -> Option<String> {
        try_os()?;
        Storage::get_item(key)
    }

    fn set(&self, key: &str, value: String) {
        if try_os().is_some() && Storage::set_item(key, value).is_err() {
            log(
                LogLevel::Warn,
                "firebase",
                "the storage is full; what was saved ends with this run",
            );
        }
    }

    fn remove(&self, key: &str) {
        if try_os().is_some() {
            Storage::remove_item(key);
        }
    }
}

pub(crate) fn store_key(app_name: &str) -> String {
    format!("nsh.firebase.installations.{app_name}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StoredInstallation {
    pub fid: String,
    pub refresh_token: String,
}

impl StoredInstallation {
    pub(crate) fn encode(&self) -> String {
        json!({
            "v": 1,
            "fid": self.fid,
            "refreshToken": self.refresh_token,
        })
        .to_string()
    }

    pub(crate) fn decode(text: &str) -> Option<Self> {
        let record: serde_json::Value = serde_json::from_str(text).ok()?;
        let record = record.as_object()?;
        if record.get("v").and_then(serde_json::Value::as_u64) != Some(1) {
            return None;
        }
        let string = |name: &str| -> Option<String> {
            record
                .get(name)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        Some(Self {
            fid: string("fid")?,
            refresh_token: string("refreshToken")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> StoredInstallation {
        StoredInstallation {
            fid: "c0123456789abcdef-_xyz".to_owned(),
            refresh_token: "refresh-1".to_owned(),
        }
    }

    #[test]
    fn the_record_round_trips_through_camel_case_json() {
        let text = record().encode();
        assert!(text.contains("\"refreshToken\""));
        assert!(text.contains("\"v\":1"));
        let back = StoredInstallation::decode(&text).unwrap();
        assert_eq!(back, record());
    }

    #[test]
    fn a_corrupt_or_wrong_version_record_is_absent() {
        assert_eq!(StoredInstallation::decode("not json"), None);
        assert_eq!(StoredInstallation::decode(r#"{"v":2}"#), None);
        assert_eq!(
            StoredInstallation::decode(r#"{"v":1,"fid":"c0123456789abcdef-_xyz"}"#),
            None
        );
    }

    #[test]
    fn the_store_key_names_the_app() {
        assert_eq!(
            store_key("[DEFAULT]"),
            "nsh.firebase.installations.[DEFAULT]"
        );
    }

    #[test]
    fn the_memory_store_keeps_what_it_is_given() {
        let store = MemoryStore::seeded([("k".to_owned(), "v".to_owned())]);
        assert_eq!(store.get("k").as_deref(), Some("v"));
        store.set("k", "v2".to_owned());
        assert_eq!(store.get("k").as_deref(), Some("v2"));
        store.remove("k");
        assert_eq!(store.get("k"), None);
    }
}
