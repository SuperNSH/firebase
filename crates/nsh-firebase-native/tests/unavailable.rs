#![cfg(not(any(target_os = "ios", target_os = "android")))]

#[test]
fn this_platform_has_no_firebase_sdk() {
    assert!(!nsh_firebase_native::available());
    let capabilities: serde_json::Value =
        serde_json::from_str(&nsh_firebase_native::capabilities()).unwrap();
    assert_eq!(
        capabilities,
        serde_json::json!({ "protocol": 2, "features": [], "products": [] })
    );
}

#[tokio::test]
async fn a_call_is_unavailable() {
    let error = nsh_firebase_native::call("firebase.messaging.permission", "{}")
        .await
        .unwrap_err();
    assert_eq!(error.code, "core/unavailable");
}
