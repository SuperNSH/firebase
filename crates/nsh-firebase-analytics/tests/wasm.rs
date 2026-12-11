#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen_test]
fn a_client_is_made_with_a_fresh_id() {
    let app = nsh_firebase_core::initialize_app(nsh_firebase_core::FirebaseOptions::demo(), "wasm")
        .unwrap();
    let client = nsh_firebase_analytics::Analytics::with_collector(
        &app,
        "http://127.0.0.1:18742",
        nsh_firebase_analytics::AnalyticsConfig::default(),
    )
    .unwrap();
    assert_eq!(client.client_id().len(), 36);
    assert_ne!(
        client.client_id(),
        nsh_firebase_analytics::storage::random_client_id()
    );
}
