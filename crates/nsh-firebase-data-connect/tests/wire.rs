use std::collections::BTreeSet;

use nsh_firebase_data_connect::{
    AnyValue, CODEC_FAILED, CacheSettings, CacheStorage, DataConnectError, Optional, OptionalState,
    PathSegment, Timestamp,
    cache::QueryCache,
    values::int64,
    wire::{ServerResponse, response_for},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

fn vectors(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().unwrap()
}

#[test]
fn answers_fail_with_the_code_of_their_status_and_body() {
    let errors = vectors(include_str!(
        "../../../contract/engine-vectors/data-connect/errors.json"
    ));
    for vector in list(&errors) {
        let body = match vector["body"].as_str() {
            Some(text) => text.to_owned(),
            None => vector["body"].to_string(),
        };
        let status = vector["status"].as_u64().unwrap() as u16;
        let error = response_for(status, &body)
            .map_err(DataConnectError::from)
            .and_then(|response| response.decode::<Value>())
            .unwrap_err();
        assert_eq!(json!(error.code), vector["code"], "{body}");
        assert_eq!(json!(error.message), vector["message"], "{body}");
        assert_eq!(error.response.is_some(), vector["response"].is_object());
    }
}

#[test]
fn a_partial_error_keeps_its_data_and_paths() {
    let body = r#"{"data":{"n":1},"errors":[{"message":"taken","path":["things",0]}]}"#;
    let error = response_for(200, body)
        .unwrap()
        .decode::<Value>()
        .unwrap_err();
    let response = error.response.unwrap();
    assert_eq!(response.raw_data, json!({ "n": 1 }));
    assert_eq!(response.data::<Value>(), Some(json!({ "n": 1 })));
    assert_eq!(response.data::<String>(), None);
    let path = [
        PathSegment::Field("things".to_owned()),
        PathSegment::Index(0),
    ];
    assert_eq!(response.errors[0].path, path);
    assert_eq!(response.errors[0].message, "taken");
}

#[test]
fn data_of_another_shape_fails_without_repeating_it() {
    let response = response_for(200, r#"{"data":"secret"}"#).unwrap();
    let error = response.decode::<u32>().unwrap_err();
    assert_eq!(error.code, CODEC_FAILED);
    assert!(!error.to_string().contains("secret"));
}

fn cache() -> QueryCache {
    let settings = CacheSettings {
        storage: CacheStorage::Memory,
        ..CacheSettings::default()
    };
    QueryCache::new(settings, "test")
}

#[test]
fn the_cache_reads_back_what_it_was_given() {
    let cases = vectors(include_str!(
        "../../../contract/engine-vectors/data-connect/cache.json"
    ));
    for case in list(&cases) {
        let cache = cache();
        for step in list(&case["steps"]) {
            if let Some(query) = step["write"].as_str() {
                cache.write(None, query, &ServerResponse::read(step));
            } else {
                let read = cache.read(None, step["read"].as_str().unwrap(), true);
                assert_eq!(read.unwrap_or_default(), step["data"], "{}", case["name"]);
            }
        }
    }
}

#[test]
fn a_changed_entity_names_the_queries_it_is_in() {
    let cache = cache();
    let answer = |title: &str| {
        ServerResponse::read(&json!({
            "data": { "movie": { "title": title } },
            "extensions": { "dataConnect": [{ "path": ["movie"], "entityId": "m1" }] },
        }))
    };
    assert_eq!(cache.write(None, "A", &answer("Alien")), BTreeSet::new());
    assert_eq!(cache.write(None, "B", &answer("Alien")), BTreeSet::new());
    let impacted = cache.write(None, "B", &answer("Aliens"));
    assert_eq!(impacted, BTreeSet::from(["A".to_owned()]));
}

#[test]
fn a_cached_answer_goes_stale_and_belongs_to_one_user() {
    let cache = cache();
    let answer = |ttl: f64| {
        ServerResponse::read(&json!({ "data": { "n": 1 }, "extensions": { "ttl": ttl } }))
    };
    cache.write(Some("u1"), "A", &answer(-1.0));
    assert_eq!(cache.read(Some("u1"), "A", false), None);
    assert!(cache.read(Some("u1"), "A", true).is_some());
    assert_eq!(cache.read(Some("u2"), "A", true), None);
    assert_eq!(cache.read(None, "A", true), None);
    cache.write(Some("u1"), "A", &answer(600.0));
    assert!(cache.read(Some("u1"), "A", false).is_some());
}

#[test]
fn timestamps_keep_their_nanoseconds() {
    let vectors = vectors(include_str!(
        "../../../contract/engine-vectors/data-connect/timestamps.json"
    ));
    for vector in list(&vectors["valid"]) {
        let timestamp: Timestamp = serde_json::from_value(vector["text"].clone()).unwrap();
        assert_eq!(json!(timestamp.seconds), vector["seconds"], "{vector}");
        assert_eq!(json!(timestamp.nanoseconds), vector["nanoseconds"]);
        assert_eq!(json!(timestamp), vector["json"]);
    }
    for text in list(&vectors["invalid"]) {
        let error = Timestamp::from_json(text.as_str().unwrap()).unwrap_err();
        assert_eq!(error.code, CODEC_FAILED, "{text}");
    }
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Variables {
    #[serde(default, skip_serializing_if = "Optional::is_unset")]
    rating: Optional<u32>,
    #[serde(with = "int64")]
    views: i64,
    extra: AnyValue,
}

#[test]
fn an_optional_that_was_never_set_is_left_out() {
    let mut variables = Variables::default();
    assert_eq!(variables.rating.state(), OptionalState::Unset);
    let plain = json!({ "views": "0", "extra": null });
    assert_eq!(json!(variables), plain);
    assert_eq!(
        serde_json::from_value::<Variables>(plain).unwrap(),
        variables
    );
    variables.rating.set(None);
    assert_eq!(variables.rating.state(), OptionalState::Set);
    assert_eq!(json!(variables)["rating"], Value::Null);
    assert!(json!(variables).get("rating").is_some());
    variables.rating = Optional::of(Some(5));
    variables.views = i64::MAX;
    variables.extra = AnyValue(json!({ "a": [1] }));
    let full = json!({ "rating": 5, "views": "9223372036854775807", "extra": { "a": [1] } });
    assert_eq!(json!(variables), full);
    assert_eq!(
        serde_json::from_value::<Variables>(full).unwrap(),
        variables
    );
}
