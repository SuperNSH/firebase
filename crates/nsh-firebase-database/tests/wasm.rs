#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen_test]
fn two_pushes_in_different_milliseconds_have_different_randomness() {
    use nsh_firebase_database::push_id;
    assert_ne!(push_id(1)[8..], push_id(2)[8..]);
}
