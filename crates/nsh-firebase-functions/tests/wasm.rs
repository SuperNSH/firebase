#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

use nsh_firebase_functions::{FunctionsConfig, callable_url, request_body, result_from_response};

#[wasm_bindgen_test]
fn a_call_is_encoded_and_its_answer_read() {
    let url = callable_url(&FunctionsConfig::default(), "demo-nsh", "ping");
    assert_eq!(url, "https://us-central1-demo-nsh.cloudfunctions.net/ping");
    let sent = request_body(&serde_json::json!({ "a": 1 }));
    assert_eq!(sent, r#"{"data":{"a":1}}"#);
    let answer = result_from_response(200, r#"{"result":{"pong":true}}"#).unwrap();
    assert_eq!(answer, serde_json::json!({ "pong": true }));
}
