#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

use nsh_firebase_core::{FirebaseOptions, initialize_app};
use nsh_firebase_storage::FirebaseStorage;

#[wasm_bindgen_test]
fn a_reference_is_made_in_the_default_bucket() {
    let app = initialize_app(FirebaseOptions::demo(), "wasm").unwrap();
    let file = FirebaseStorage::new(&app).unwrap().r#ref("/photos/a.png");
    assert_eq!(file.full_path(), "photos/a.png");
    assert_eq!(file.name(), "a.png");
    assert_eq!(file.bucket(), "demo-nsh.firebasestorage.app");
}
