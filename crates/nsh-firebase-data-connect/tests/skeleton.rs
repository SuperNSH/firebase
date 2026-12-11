use nsh_firebase_core::error::UNAVAILABLE;
use nsh_firebase_data_connect::DataConnect;

#[tokio::test]
async fn every_call_fails_as_unavailable() {
    let client = DataConnect;
    assert_eq!(
        client.execute_query("List").await.unwrap_err().code,
        UNAVAILABLE
    );
    assert_eq!(
        client.execute_mutation("Add").await.unwrap_err().code,
        UNAVAILABLE
    );
}
