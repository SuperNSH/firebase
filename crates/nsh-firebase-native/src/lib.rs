mod bridge;
mod module;

#[cfg_attr(nshfb_apple, path = "apple.rs")]
#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(not(any(nshfb_apple, target_os = "android")), path = "unavailable.rs")]
mod platform;

pub use bridge::{Events, NativeError, NativeEvent, subscribe};
pub use module::FirebaseNative;

use std::time::Duration;

use nsh_core::prelude::*;

const PROTOCOL: u32 = 2;
const CALL_TIMEOUT: Duration = Duration::from_secs(30);

pub fn available() -> bool {
    !platform::products().is_empty()
}

pub fn capabilities() -> String {
    let features: [&str; 0] = [];
    serde_json::json!({
        "protocol": PROTOCOL,
        "products": platform::products(),
        "features": features,
    })
    .to_string()
}

pub async fn call(name: &str, json: &str) -> Result<String, NativeError> {
    let pending = bridge::begin();
    platform::call(pending.id(), name, json)?;
    pending.wait(CALL_TIMEOUT).await
}

#[native_module("nsh-firebase-native")]
fn native(registry: &mut Registry) {
    #[cfg(all(target_os = "ios", not(nshfb_apple)))]
    log::warn!(
        "nsh-firebase-native: built without the Firebase SDKs; run scripts/native/build-apple.sh"
    );
    registry.module::<FirebaseNative>();
}
