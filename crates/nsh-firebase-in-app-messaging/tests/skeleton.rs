use nsh_firebase_core::error::UNAVAILABLE;
use nsh_firebase_in_app_messaging::InAppMessaging;

#[tokio::test]
async fn every_call_fails_as_unavailable() {
    let client = InAppMessaging;
    assert_eq!(
        client.trigger_event("opened").await.unwrap_err().code,
        UNAVAILABLE
    );
    assert_eq!(
        client.set_suppressed(true).await.unwrap_err().code,
        UNAVAILABLE
    );
    assert_eq!(
        client
            .set_data_collection_enabled(true)
            .await
            .unwrap_err()
            .code,
        UNAVAILABLE
    );
}
