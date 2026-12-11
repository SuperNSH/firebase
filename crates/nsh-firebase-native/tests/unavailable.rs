#![cfg(not(any(target_os = "ios", target_os = "android", target_arch = "wasm32")))]

use serde_json::{Value, json};

#[test]
fn this_platform_has_no_firebase_sdk() {
    assert!(!nsh_firebase_native::available());
    let capabilities: Value = serde_json::from_str(&nsh_firebase_native::capabilities()).unwrap();
    assert_eq!(capabilities["protocol"], 2);
    assert_eq!(capabilities["platform"], std::env::consts::OS);
    assert_eq!(capabilities["products"], json!([]));
    assert_eq!(capabilities["features"], json!(["session", "secure-store"]));
    assert_eq!(capabilities["configured"], false);
}

#[tokio::test]
async fn every_call_of_the_contract_is_unavailable() {
    for (name, _) in nsh_firebase_core::wire_gen::CALLS {
        let error = nsh_firebase_native::call(name, "{}").await.unwrap_err();
        assert_eq!(error.code, "core/unavailable", "{name}");
    }
}

#[test]
fn install_gives_rust_products_a_host_that_lists_nothing() {
    nsh_firebase_native::install();
    let capabilities = nsh_firebase_core::default_host().capabilities().unwrap();
    assert_eq!(capabilities.products, Vec::<String>::new());
    assert!(!capabilities.lists("firebase.messaging.token"));
    assert!(capabilities.lists("firebase.auth.openSession"));
}
