use nsh_firebase_app_distribution::AppDistribution;
use nsh_firebase_core::error::UNAVAILABLE;

#[tokio::test]
async fn every_call_fails_as_unavailable() {
    let client = AppDistribution;
    assert_eq!(
        client.is_tester_signed_in().await.unwrap_err().code,
        UNAVAILABLE
    );
    assert_eq!(client.sign_in_tester().await.unwrap_err().code, UNAVAILABLE);
    assert_eq!(
        client.sign_out_tester().await.unwrap_err().code,
        UNAVAILABLE
    );
    assert_eq!(
        client.check_for_update().await.unwrap_err().code,
        UNAVAILABLE
    );
}
