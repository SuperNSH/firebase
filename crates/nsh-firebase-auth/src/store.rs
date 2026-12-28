use std::collections::BTreeMap;
use std::future::ready;
use std::sync::Mutex;

use futures_util::future::LocalBoxFuture;

use nsh_firebase_core::{FirebaseError, error::UNAVAILABLE, lock};
use serde_json::{Value as JsonValue, json};

use crate::{
    mfa::stored_factors,
    user::{AuthUser, UserInfo, UserMetadata},
    wire::{list_of, text_of},
};

pub trait KeyValueStore: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: String);
    fn remove(&self, key: &str);

    fn set_access_group(&self, _group: Option<&str>) -> Result<(), FirebaseError> {
        Err(FirebaseError::new(
            UNAVAILABLE,
            "this persistence has no access groups",
        ))
    }

    fn use_access_group<'a>(
        &'a self,
        group: Option<&'a str>,
        _key: &'a str,
    ) -> LocalBoxFuture<'a, Result<(), FirebaseError>> {
        Box::pin(ready(self.set_access_group(group)))
    }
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
        nsh_core::storage::Storage::get_item(key)
    }

    fn set(&self, key: &str, value: String) {
        let _ = nsh_core::storage::Storage::set_item(key, value);
    }

    fn remove(&self, key: &str) {
        nsh_core::storage::Storage::remove_item(key);
    }
}

pub(crate) fn store_key(app_name: &str) -> String {
    format!("nsh.firebase.auth.{app_name}")
}

pub(crate) fn record_of(user: &AuthUser) -> JsonValue {
    let providers: Vec<JsonValue> = user
        .provider_data
        .iter()
        .map(|info| {
            json!({
                "providerId": info.provider_id,
                "uid": info.uid,
                "displayName": info.display_name,
                "email": info.email,
                "phoneNumber": info.phone_number,
                "photoURL": info.photo_url,
            })
        })
        .collect();
    let factors: Vec<JsonValue> = user
        .enrolled_factors
        .iter()
        .map(|factor| {
            json!({
                "uid": factor.uid,
                "displayName": factor.display_name,
                "enrollmentTime": factor.enrollment_time,
                "factorId": factor.factor_id.as_str(),
                "phoneNumber": factor.phone_number,
            })
        })
        .collect();
    json!({
        "v": 1,
        "uid": user.uid,
        "email": user.email,
        "isAnonymous": user.is_anonymous,
        "idToken": user.id_token,
        "refreshToken": user.refresh_token,
        "expiresAtMs": user.expires_at_ms,
        "nextRefreshAtMs": user.next_refresh_at_ms,
        "displayName": user.display_name,
        "photoURL": user.photo_url,
        "phoneNumber": user.phone_number,
        "emailVerified": user.email_verified,
        "tenantId": user.tenant_id,
        "providerData": providers,
        "metadata": {
            "creationTime": user.metadata.creation_time,
            "lastSignInTime": user.metadata.last_sign_in_time,
        },
        "enrolledFactors": factors,
    })
}

pub(crate) fn encode(user: &AuthUser) -> String {
    record_of(user).to_string()
}

pub(crate) fn decode(text: &str) -> Option<AuthUser> {
    let record: JsonValue = serde_json::from_str(text).ok()?;
    if record.get("v").and_then(JsonValue::as_u64) != Some(1) {
        return None;
    }
    let string = |name: &str| {
        record
            .get(name)
            .and_then(JsonValue::as_str)
            .map(str::to_owned)
    };
    let number = |name: &str| record.get(name).and_then(JsonValue::as_u64);
    let metadata = record.get("metadata").cloned().unwrap_or_default();
    Some(AuthUser {
        uid: string("uid")?,
        email: string("email"),
        is_anonymous: record.get("isAnonymous").and_then(JsonValue::as_bool)?,
        id_token: string("idToken")?,
        refresh_token: string("refreshToken")?,
        expires_at_ms: number("expiresAtMs")?,
        next_refresh_at_ms: number("nextRefreshAtMs")?,
        display_name: string("displayName"),
        photo_url: string("photoURL"),
        phone_number: string("phoneNumber"),
        email_verified: record.get("emailVerified") == Some(&JsonValue::Bool(true)),
        tenant_id: string("tenantId"),
        provider_data: list_of(&record, "providerData")
            .filter_map(stored_provider)
            .collect(),
        metadata: UserMetadata {
            creation_time: text_of(&metadata, "creationTime"),
            last_sign_in_time: text_of(&metadata, "lastSignInTime"),
        },
        enrolled_factors: stored_factors(&record),
    })
}

fn stored_provider(info: &JsonValue) -> Option<UserInfo> {
    Some(UserInfo {
        provider_id: text_of(info, "providerId")?,
        uid: text_of(info, "uid").unwrap_or_default(),
        display_name: text_of(info, "displayName"),
        email: text_of(info, "email"),
        phone_number: text_of(info, "phoneNumber"),
        photo_url: text_of(info, "photoURL"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{constants::FactorId, mfa::MultiFactorInfo};

    fn user() -> AuthUser {
        AuthUser {
            uid: "u1".to_owned(),
            email: Some("e@x.test".to_owned()),
            id_token: "it".to_owned(),
            refresh_token: "rt".to_owned(),
            expires_at_ms: 1_000_000,
            next_refresh_at_ms: 990_000,
            display_name: Some("Ada".to_owned()),
            provider_data: vec![UserInfo {
                provider_id: "password".to_owned(),
                uid: "e@x.test".to_owned(),
                ..UserInfo::default()
            }],
            enrolled_factors: vec![MultiFactorInfo {
                uid: "factor".to_owned(),
                display_name: None,
                enrollment_time: "2026-01-01T09:00:00Z".to_owned(),
                factor_id: FactorId::Phone,
                phone_number: Some("+15555550100".to_owned()),
            }],
            ..AuthUser::default()
        }
    }

    #[test]
    fn the_record_round_trips_through_camel_case_json() {
        let text = encode(&user());
        assert!(text.contains("\"isAnonymous\""));
        assert!(text.contains("\"refreshToken\""));
        assert_eq!(decode(&text), Some(user()));
    }

    #[test]
    fn a_record_of_an_older_version_still_decodes() {
        let old = r#"{"v":1,"uid":"u1","email":null,"isAnonymous":true,"idToken":"it",
            "refreshToken":"rt","expiresAtMs":1000000,"nextRefreshAtMs":990000}"#;
        let user = decode(old).unwrap();
        assert_eq!((user.uid.as_str(), user.is_anonymous), ("u1", true));
        assert!(user.provider_data.is_empty());
    }

    #[test]
    fn a_corrupt_or_wrong_version_record_is_absent() {
        assert_eq!(decode("not json"), None);
        assert_eq!(decode(r#"{"v":2}"#), None);
        assert_eq!(decode(r#"{"v":1,"uid":"u1"}"#), None);
    }

    #[test]
    fn the_store_key_names_the_app() {
        assert_eq!(store_key("[DEFAULT]"), "nsh.firebase.auth.[DEFAULT]");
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
