use std::hash::{BuildHasher, Hasher, RandomState};

pub fn random_bytes(out: &mut [u8]) {
    if !fill(out) {
        for slot in out {
            *slot = RandomState::new().build_hasher().finish() as u8;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fill(out: &mut [u8]) -> bool {
    getrandom::fill(out).is_ok()
}

// why: NSH builds the web with getrandom's custom backend, and only nsh-js defines its symbol, so a Rust app with getrandom does not link.
#[cfg(target_arch = "wasm32")]
fn fill(out: &mut [u8]) -> bool {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(catch, js_namespace = ["globalThis", "crypto"], js_name = getRandomValues)]
        fn get_random_values(bytes: &js_sys::Uint8Array) -> Result<(), JsValue>;
    }

    let bytes = js_sys::Uint8Array::new_with_length(out.len() as u32);
    if get_random_values(&bytes).is_err() {
        return false;
    }
    bytes.copy_to(out);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_fills_differ() {
        let (mut first, mut second) = ([0; 16], [0; 16]);
        random_bytes(&mut first);
        random_bytes(&mut second);
        assert_ne!(first, second);
    }
}
