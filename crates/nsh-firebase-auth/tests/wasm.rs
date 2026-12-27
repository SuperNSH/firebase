#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

use nsh_firebase_auth::{ActionCodeOperation, parse_action_code_url};

#[wasm_bindgen_test]
fn an_action_link_is_read() {
    let link =
        "https://demo-nsh.firebaseapp.com/__/auth/action?apiKey=k&mode=resetPassword&oobCode=c";
    let parsed = parse_action_code_url(link).unwrap();
    assert_eq!(parsed.code, "c");
    assert_eq!(parsed.operation, ActionCodeOperation::PasswordReset);
}
