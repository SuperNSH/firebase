#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

use nsh_firebase_database::push_id;

#[wasm_bindgen_test]
fn two_pushes_in_different_milliseconds_have_different_randomness() {
    assert_ne!(push_id(1)[8..], push_id(2)[8..]);
}

#[wasm_bindgen_test]
fn a_push_takes_its_randomness_from_the_hosts_crypto() {
    js_sys::eval("globalThis.crypto.getRandomValues = (bytes) => bytes.fill(7)").unwrap();
    assert_eq!(&push_id(3)[8..], "6".repeat(12));
}
