use std::collections::{BTreeMap, BTreeSet};

use nsh_firebase_core::random_bytes;
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};

use crate::value::NO_FETCH_YET;

const RECORD_VERSION: u64 = 1;
const MAX_BACKOFF_MS: f64 = 4.0 * 60.0 * 60.0 * 1000.0;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FetchResponse {
    pub status: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub e_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<BTreeMap<String, String>>,
    pub template_version: u64,
    pub experiments: Vec<JsonValue>,
    pub rollouts: Vec<JsonValue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Backoff {
    pub end_ms: u64,
    pub failures: u32,
}

impl Backoff {
    pub(crate) fn after(failures: u32, interval_ms: f64, now_ms: u64) -> Self {
        let mut bytes = [0; 2];
        random_bytes(&mut bytes);
        let random = f64::from(u16::from_le_bytes(bytes)) / f64::from(u16::MAX);
        let base = interval_ms * 2_f64.powi(failures.min(32) as i32);
        let wait = (base * (0.5 + random)).min(MAX_BACKOFF_MS);
        Self {
            end_ms: now_ms + wait as u64,
            failures: failures + 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConfigState {
    pub status: String,
    pub fetch_time_ms: Option<u64>,
    pub fetched: Option<FetchResponse>,
    pub active: Option<BTreeMap<String, String>>,
    pub active_etag: Option<String>,
    pub active_version: u64,
    pub signals: BTreeMap<String, String>,
    pub throttle: Option<Backoff>,
    pub realtime: Option<Backoff>,
}

impl Default for ConfigState {
    fn default() -> Self {
        Self {
            status: NO_FETCH_YET.to_owned(),
            fetch_time_ms: None,
            fetched: None,
            active: None,
            active_etag: None,
            active_version: 0,
            signals: BTreeMap::new(),
            throttle: None,
            realtime: None,
        }
    }
}

impl ConfigState {
    pub(crate) fn encode(&self, app_id: &str) -> String {
        let mut record = json!(self);
        record["v"] = json!(RECORD_VERSION);
        record["appId"] = json!(app_id);
        record.to_string()
    }

    pub(crate) fn decode(app_id: &str, text: &str) -> Option<Self> {
        let record: JsonValue = serde_json::from_str(text).ok()?;
        let is_ours = record.get("v").and_then(JsonValue::as_u64) == Some(RECORD_VERSION)
            && record.get("appId").and_then(JsonValue::as_str) == Some(app_id);
        is_ours.then(|| serde_json::from_value(record).ok())?
    }
}

pub(crate) fn state_key(app: &str, namespace: &str) -> String {
    format!("nsh.firebase.remote-config.{app}.{namespace}")
}

fn affecting(key: &str, all: &[JsonValue], fields: &[&str]) -> Vec<JsonValue> {
    all.iter()
        .filter(|item| {
            item["affectedParameterKeys"]
                .as_array()
                .is_some_and(|keys| keys.iter().any(|known| known == key))
        })
        .map(|item| fields.iter().map(|field| item[*field].clone()).collect())
        .collect()
}

fn fingerprint(key: &str, response: Option<&FetchResponse>) -> [Vec<JsonValue>; 2] {
    let Some(response) = response else {
        return [Vec::new(), Vec::new()];
    };
    let experiments: Vec<JsonValue> = response
        .experiments
        .iter()
        .filter(|item| {
            let id = item["experimentId"].as_str().unwrap_or_default();
            !id.starts_with("_exp_rollout")
        })
        .cloned()
        .collect();
    let experiment_fields = [
        "experimentId",
        "variantId",
        "timeToLiveMillis",
        "triggerTimeoutMillis",
    ];
    [
        affecting(key, &experiments, &experiment_fields),
        affecting(key, &response.rollouts, &["rolloutId", "variantId"]),
    ]
}

pub(crate) fn changed_keys(
    active: &BTreeMap<String, String>,
    before: Option<&FetchResponse>,
    after: &FetchResponse,
) -> BTreeSet<String> {
    let empty = BTreeMap::new();
    let config = after.config.as_ref().unwrap_or(&empty);
    active
        .keys()
        .chain(config.keys())
        .filter(|key| {
            active.get(*key) != config.get(*key)
                || fingerprint(key, before) != fingerprint(key, Some(after))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_record_round_trips_and_another_apps_is_absent() {
        let state = ConfigState {
            fetched: Some(FetchResponse {
                status: 200,
                e_tag: Some("etag-1".to_owned()),
                config: Some(config(&[("a", "1")])),
                template_version: 7,
                ..FetchResponse::default()
            }),
            throttle: Some(Backoff {
                end_ms: 5,
                failures: 1,
            }),
            ..ConfigState::default()
        };
        let text = state.encode("app-1");
        assert!(text.contains("\"eTag\":\"etag-1\""), "{text}");
        assert_eq!(ConfigState::decode("app-1", &text), Some(state));
        assert_eq!(ConfigState::decode("app-2", &text), None);
        assert_eq!(ConfigState::decode("app-1", "{"), None);
        let incomplete = r#"{"v":1,"appId":"app-1"}"#;
        assert_eq!(ConfigState::decode("app-1", incomplete), None);
    }

    #[test]
    fn a_backoff_doubles_with_jitter_up_to_four_hours() {
        for (failures, least, most) in [(0, 500, 1_500), (3, 4_000, 12_000)] {
            let backoff = Backoff::after(failures, 1000.0, 0);
            assert!((least..=most).contains(&backoff.end_ms), "{backoff:?}");
            assert_eq!(backoff.failures, failures + 1);
        }
        assert_eq!(Backoff::after(40, 1000.0, 0).end_ms, 4 * 60 * 60 * 1000);
    }

    #[test]
    fn values_experiments_and_rollouts_change_a_key() {
        let before = FetchResponse::default();
        let after = FetchResponse {
            config: Some(config(&[("same", "1"), ("new", "2"), ("tested", "3")])),
            experiments: vec![json!({ "experimentId": "e", "affectedParameterKeys": ["tested"] })],
            ..FetchResponse::default()
        };
        let active = config(&[("same", "1"), ("gone", "1"), ("tested", "3")]);
        let changed = changed_keys(&active, Some(&before), &after);
        assert_eq!(
            changed.into_iter().collect::<Vec<_>>(),
            ["gone", "new", "tested"]
        );
    }
}
