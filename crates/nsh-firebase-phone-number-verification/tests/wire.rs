#[path = "../../nsh-firebase-messaging/tests/support/vectors.rs"]
mod vectors;

use std::sync::{Arc, Mutex};

use nsh_firebase_core::{lock, set_default_host};
use nsh_firebase_phone_number_verification::{PhoneNumberVerification, pnv_error_code};
use vectors::{Fake, check_call, vector};

static TURN: Mutex<()> = Mutex::new(());

fn run(work: impl Future<Output = ()>) {
    let _turn = lock(&TURN);
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(work);
    set_default_host(None);
}

fn install(reply: usize) -> Arc<Fake> {
    let fake = Fake::new("phoneNumberVerification", reply);
    set_default_host(Some(fake.clone()));
    fake
}

#[test]
fn every_call_emits_its_vector_and_maps_its_error() {
    run(async {
        let fake = install(0);
        let p = PhoneNumberVerification;
        assert!(p.is_supported());
        check_call!(
            fake,
            "firebase.phoneNumberVerification.supportInfo",
            p.support_info(Some(3))
        );
        check_call!(
            fake,
            "firebase.phoneNumberVerification.verifiedNumber",
            p.verified_number()
        );
        check_call!(
            fake,
            "firebase.phoneNumberVerification.enableTestSession",
            p.enable_test_session("fake-token")
        );
        check_call!(
            fake,
            "firebase.phoneNumberVerification.digitalCredentialPayload",
            p.digital_credential_payload("fake-nonce")
        );
        check_call!(
            fake,
            "firebase.phoneNumberVerification.exchangeCredential",
            p.exchange_credential("response")
        );
        assert!(fake.missing().is_empty());
        let support = p.support_info(None).await.unwrap();
        let replies = &vector("firebase.phoneNumberVerification.supportInfo")["replies"];
        assert_eq!(
            serde_json::to_value(support).unwrap(),
            replies[0]["results"]
        );
        assert_eq!(fake.calls().pop().unwrap().1, serde_json::json!({}));
    });
}

#[test]
fn a_verified_number_has_its_nonce_and_claims_or_none() {
    run(async {
        let replies = vector("firebase.phoneNumberVerification.verifiedNumber")["replies"].clone();
        for (index, reply) in replies.as_array().unwrap().iter().enumerate() {
            install(index);
            let number = PhoneNumberVerification.verified_number().await.unwrap();
            assert_eq!(
                Some(number.phone_number.as_str()),
                reply["phoneNumber"].as_str()
            );
            assert_eq!(
                Some(number.expiration_timestamp_ms),
                reply["expirationTimestamp"].as_i64()
            );
            assert_eq!(
                Some(number.issued_at_timestamp_ms),
                reply["issuedAtTimestamp"].as_i64()
            );
            assert_eq!(number.nonce.as_deref(), reply["nonce"].as_str());
            assert_eq!(number.claims.as_ref(), reply.get("claims"));
            assert!(!format!("{number:?}").contains("fake-token"));
            let exchanged = PhoneNumberVerification
                .exchange_credential("response")
                .await;
            assert_eq!(exchanged.unwrap(), number);
        }
    });
}

#[test]
fn empty_arguments_are_refused_before_the_native_call() {
    run(async {
        let fake = install(0);
        let p = PhoneNumberVerification;
        for error in [
            p.enable_test_session("").await.err(),
            p.digital_credential_payload("").await.err(),
            p.exchange_credential("").await.err(),
        ] {
            assert_eq!(error.unwrap().code, "core/invalid-argument");
        }
        assert!(fake.calls().is_empty());
    });
}

#[test]
fn every_call_is_unavailable_without_native_code() {
    run(async {
        set_default_host(None);
        let p = PhoneNumberVerification;
        assert!(!p.is_supported());
        for error in [
            p.support_info(None).await.err(),
            p.verified_number().await.err(),
            p.enable_test_session("fake-token").await.err(),
            p.digital_credential_payload("fake-nonce").await.err(),
            p.exchange_credential("response").await.err(),
        ] {
            assert_eq!(error.unwrap().code, "core/unavailable");
        }
    });
}

#[test]
fn the_error_codes_are_those_of_react_native_firebase() {
    assert_eq!(
        pnv_error_code::CARRIER_NOT_SUPPORTED,
        "pnv/carrier-not-supported"
    );
    assert_eq!(pnv_error_code::UNKNOWN, "pnv/unknown");
}
