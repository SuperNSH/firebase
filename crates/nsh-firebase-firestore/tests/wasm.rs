#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

use nsh_firebase_core::{FirebaseOptions, initialize_app};
use nsh_firebase_firestore::{Timestamp, get_firestore};

#[wasm_bindgen_test]
fn new_documents_get_ids_from_the_hosts_crypto_and_time_from_its_clock() {
    let app = initialize_app(FirebaseOptions::demo(), "wasm").unwrap();
    let cities = get_firestore(&app, None).collection("cities").unwrap();
    let (first, second) = (cities.new_doc(), cities.new_doc());
    assert_eq!(first.id().len(), 20);
    assert_ne!(first.id(), second.id());
    assert!(Timestamp::now().seconds() > 1_577_836_800);
}
