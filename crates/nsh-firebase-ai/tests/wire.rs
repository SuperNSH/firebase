use std::{collections::BTreeSet, fs, path::Path};

use nsh_firebase_ai::ai_error_code as codes;
use serde_json::Value as JsonValue;

#[test]
fn the_codes_are_the_contracts_and_no_call_is_native() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract/wire.json");
    let wire: JsonValue = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let contract: BTreeSet<&str> = wire["codes"]["ai"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(JsonValue::as_str)
        .collect();
    let named = BTreeSet::from([
        codes::ERROR,
        codes::REQUEST_ERROR,
        codes::RESPONSE_ERROR,
        codes::FETCH_ERROR,
        codes::SESSION_CLOSED,
        codes::INVALID_CONTENT,
        codes::API_NOT_ENABLED,
        codes::INVALID_SCHEMA,
        codes::NO_API_KEY,
        codes::NO_APP_ID,
        codes::NO_MODEL,
        codes::NO_PROJECT_ID,
        codes::PARSE_FAILED,
        codes::UNSUPPORTED,
    ]);
    assert_eq!(named, contract);
    let calls = wire["calls"].to_string();
    assert!(!calls.contains("firebase.ai."));
    assert!(!calls.contains("firebase.vertexai."));
}
