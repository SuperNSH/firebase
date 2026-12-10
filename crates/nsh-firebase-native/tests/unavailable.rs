#![cfg(not(any(target_os = "ios", target_os = "android")))]

#[test]
fn this_platform_has_no_firebase_sdk() {
    assert!(!nsh_firebase_native::available());
    assert_eq!(
        nsh_firebase_native::capabilities(),
        r#"{"features":[],"products":[]}"#
    );
}

#[tokio::test]
async fn a_call_is_unavailable() {
    let error = nsh_firebase_native::call("firebase.messaging.permission", "{}")
        .await
        .unwrap_err();
    assert_eq!(error.code, "core/unavailable");
}
