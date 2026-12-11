use nsh_firebase_core::error::UNAVAILABLE;
use nsh_firebase_phone_number_verification::PhoneNumberVerification;

#[tokio::test]
async fn every_call_fails_as_unavailable() {
    let client = PhoneNumberVerification;
    assert_eq!(
        client.support_info(None).await.unwrap_err().code,
        UNAVAILABLE
    );
    assert_eq!(
        client.verified_number().await.unwrap_err().code,
        UNAVAILABLE
    );
    assert_eq!(
        client.enable_test_session("fake").await.unwrap_err().code,
        UNAVAILABLE
    );
    assert_eq!(
        client
            .digital_credential_payload("fake")
            .await
            .unwrap_err()
            .code,
        UNAVAILABLE
    );
    assert_eq!(
        client.exchange_credential("fake").await.unwrap_err().code,
        UNAVAILABLE
    );
}
