use std::collections::BTreeMap;
use std::sync::Mutex;

use serde_json::json;

use crate::sync::lock;

pub trait KeyValueStore: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: String);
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
}

pub struct EngineStore;

impl KeyValueStore for EngineStore {
    fn get(&self, key: &str) -> Option<String> {
        nsh_core::storage::Storage::get_item(key)
    }

    fn set(&self, key: &str, value: String) {
        let _ = nsh_core::storage::Storage::set_item(key, value);
    }
}

pub(crate) fn store_key(project_id: &str, app_id: &str) -> String {
    let _ = project_id;
    format!("nsh.firebase.app-check.{app_id}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CachedToken {
    pub token: String,
    pub expires_at_ms: u64,
}

impl CachedToken {
    pub(crate) fn encode(&self) -> String {
        json!({
            "v": 1,
            "token": self.token,
            "expiresAtMs": self.expires_at_ms,
        })
        .to_string()
    }

    pub(crate) fn decode(text: &str) -> Option<Self> {
        let record: serde_json::Value = serde_json::from_str(text).ok()?;
        let record = record.as_object()?;
        if record.get("v").and_then(serde_json::Value::as_u64) != Some(1) {
            return None;
        }
        Some(Self {
            token: record
                .get("token")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)?,
            expires_at_ms: record
                .get("expiresAtMs")
                .and_then(serde_json::Value::as_u64)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_record_round_trips_through_camel_case_json() {
        let text = CachedToken {
            token: "tok".to_owned(),
            expires_at_ms: 1_000,
        }
        .encode();
        assert!(text.contains("\"expiresAtMs\""));
        let back = CachedToken::decode(&text).unwrap();
        assert_eq!(back.token, "tok");
        assert_eq!(back.expires_at_ms, 1_000);
    }

    #[test]
    fn a_corrupt_or_wrong_version_record_is_absent() {
        assert_eq!(CachedToken::decode("not json"), None);
        assert_eq!(CachedToken::decode(r#"{"v":2}"#), None);
        assert_eq!(CachedToken::decode(r#"{"v":1,"token":"t"}"#), None);
        assert_eq!(
            CachedToken::decode(r#"{"v":1,"token":"t","expiresAtMs":-5}"#),
            None
        );
    }

    #[test]
    fn the_store_key_names_the_project_and_the_app_id() {
        assert_eq!(
            store_key("demo-nsh", "1:0:web:a"),
            "nsh.firebase.app-check.demo-nsh.1:0:web:a"
        );
        assert_ne!(store_key("demo-nsh", "a"), store_key("other", "a"));
        assert_ne!(store_key("demo-nsh", "a"), store_key("demo-nsh", "b"));
    }

    #[test]
    fn the_memory_store_keeps_what_it_is_given() {
        let store = MemoryStore::seeded([("k".to_owned(), "v".to_owned())]);
        assert_eq!(store.get("k").as_deref(), Some("v"));
        store.set("k", "v2".to_owned());
        assert_eq!(store.get("k").as_deref(), Some("v2"));
    }
}
