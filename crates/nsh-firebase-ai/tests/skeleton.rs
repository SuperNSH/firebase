use nsh_firebase_ai::FirebaseAi;
use nsh_firebase_core::error::UNAVAILABLE;

#[tokio::test]
async fn every_call_fails_as_unavailable() {
    let client = FirebaseAi;
    assert_eq!(
        client
            .generate_content("gemini", "hello")
            .await
            .unwrap_err()
            .code,
        UNAVAILABLE
    );
}
