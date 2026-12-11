#![cfg(target_arch = "wasm32")]

use wasm_bindgen_test::wasm_bindgen_test;

#[wasm_bindgen_test]
fn the_clock_reads_the_time() {
    use nsh_firebase_remote_config::{Clock, SystemClock};
    assert!(SystemClock.now_ms() > 1_577_836_800_000);
}
