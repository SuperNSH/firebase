#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

use nsh_firebase_data_connect::Timestamp;

#[wasm_bindgen_test]
fn a_timestamp_survives_the_wire_form() {
    let stamp = Timestamp::new(1_767_258_000, 120_000_000);
    assert_eq!(Timestamp::from_json(&stamp.to_json()).unwrap(), stamp);
}
