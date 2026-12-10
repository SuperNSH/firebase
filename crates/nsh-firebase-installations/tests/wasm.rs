#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen_test]
fn two_generated_ids_differ() {
    use nsh_firebase_installations::{generate_fid, is_valid_fid};
    let first = generate_fid();
    assert!(is_valid_fid(&first), "{first}");
    assert_ne!(first, generate_fid());
}
