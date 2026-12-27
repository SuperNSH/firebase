#[path = "../../nsh-firebase-messaging/tests/support/vectors.rs"]
mod vectors;

use std::sync::{Arc, Mutex};

use nsh_firebase_app_distribution::AppDistribution;
use nsh_firebase_core::{lock, set_default_host};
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
    let fake = Fake::new("appDistribution", reply);
    set_default_host(Some(fake.clone()));
    fake
}

#[test]
fn every_call_emits_its_vector_and_maps_its_error() {
    run(async {
        let fake = install(0);
        let d = AppDistribution;
        assert!(d.is_supported());
        check_call!(
            fake,
            "firebase.appDistribution.isTesterSignedIn",
            d.is_tester_signed_in()
        );
        check_call!(
            fake,
            "firebase.appDistribution.signInTester",
            d.sign_in_tester()
        );
        check_call!(
            fake,
            "firebase.appDistribution.signOutTester",
            d.sign_out_tester()
        );
        check_call!(
            fake,
            "firebase.appDistribution.checkForUpdate",
            d.check_for_update()
        );
        check_call!(
            fake,
            "firebase.appDistribution.updateIfNewReleaseAvailable",
            d.update_if_new_release_available()
        );
        assert!(fake.missing().is_empty());
    });
}

#[test]
fn a_release_comes_back_whole_or_not_at_all() {
    run(async {
        install(0);
        assert!(AppDistribution.is_tester_signed_in().await.unwrap());
        let release = AppDistribution.check_for_update().await.unwrap().unwrap();
        let replies = &vector("firebase.appDistribution.checkForUpdate")["replies"];
        assert_eq!(
            serde_json::to_value(release).unwrap(),
            replies[0]["release"]
        );
        install(1);
        assert!(AppDistribution.check_for_update().await.unwrap().is_none());
    });
}

#[test]
fn every_call_is_unavailable_without_native_code() {
    run(async {
        set_default_host(None);
        let d = AppDistribution;
        assert!(!d.is_supported());
        for error in [
            d.is_tester_signed_in().await.err(),
            d.sign_in_tester().await.err(),
            d.sign_out_tester().await.err(),
            d.check_for_update().await.err(),
            d.update_if_new_release_available().await.err(),
        ] {
            assert_eq!(error.unwrap().code, "core/unavailable");
        }
    });
}
