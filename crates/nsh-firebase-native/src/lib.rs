mod auth_events;
mod bridge;
mod files;
mod host;
mod identity;
mod local;
mod module;
#[cfg(nshfb_session)]
mod oauth;
#[cfg(nshfb_session)]
mod provider;
mod push;
#[cfg(nshfb_secure)]
mod secure;
#[cfg(nshfb_session)]
mod session;

#[cfg_attr(all(nshfb_apple, not(target_os = "macos")), path = "apple.rs")]
#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "macos", path = "apple_macos.rs")]
#[cfg_attr(
    not(any(nshfb_apple, target_os = "android", target_os = "macos")),
    path = "unavailable.rs"
)]
mod platform;

pub use bridge::{Events, NativeError, NativeEvent, subscribe};
pub use host::install;
pub use module::FirebaseNative;

use std::sync::atomic::{AtomicBool, Ordering};

use nsh_core::prelude::*;
use nsh_firebase_core::{
    Capabilities, WireCall,
    wire_gen::{CoreCapabilities, CoreConfigure, PROTOCOL},
};

static CONFIGURED: AtomicBool = AtomicBool::new(false);

pub fn available() -> bool {
    !platform::products().is_empty()
}

pub fn capabilities() -> String {
    serde_json::to_string(&current_capabilities()).unwrap_or_default()
}

fn current_capabilities() -> Capabilities {
    let identity = identity::current();
    Capabilities {
        protocol: PROTOCOL,
        platform: platform_name().to_owned(),
        sdk_version: env!("CARGO_PKG_VERSION").to_owned(),
        products: platform::products(),
        features: features(),
        application_id: identity.application_id,
        signing_sha1: identity.signing_sha1,
        configured: CONFIGURED.load(Ordering::Relaxed),
    }
}

fn platform_name() -> &'static str {
    if cfg!(target_arch = "wasm32") {
        "web"
    } else {
        std::env::consts::OS
    }
}

fn features() -> Vec<String> {
    let mut features = platform::features();
    let files = cfg!(any(target_os = "ios", target_os = "android")) && available();
    for (listed, name) in [
        (local::SESSION, "session"),
        (local::SECURE, "secure-store"),
        (files, "files"),
    ] {
        if listed {
            features.push(name.to_owned());
        }
    }
    features
}

pub async fn call(name: &str, json: &str) -> Result<String, NativeError> {
    let limit = bridge::deadline(name, json);
    let reply = match local::call(name, json) {
        Some(work) => bridge::within(limit, work).await,
        None => {
            let pending = bridge::bridge().begin();
            platform::call(pending.id(), name, json)?;
            bridge::within(limit, pending.wait()).await
        }
    };
    if name == CoreConfigure::NAME && reply.is_ok() {
        CONFIGURED.store(true, Ordering::Relaxed);
    }
    if cfg!(target_os = "macos") && name == CoreCapabilities::NAME {
        return reply.map(filter_capabilities);
    }
    reply
}

fn filter_capabilities(body: String) -> String {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&body) else {
        return body;
    };
    let allowed = platform::products();
    if let Some(products) = value.get_mut("products").and_then(|v| v.as_array_mut()) {
        products.retain(|item| {
            item.as_str()
                .is_some_and(|name| allowed.iter().any(|p| p == name))
        });
    }
    serde_json::to_string(&value).unwrap_or(body)
}

#[native_module("nsh-firebase-native")]
fn native(registry: &mut Registry) {
    #[cfg(all(target_os = "ios", not(nshfb_apple)))]
    log::warn!("nsh-firebase-native: built without the Firebase SDKs; run nsh-firebase setup");
    platform::register();
    auth_events::register();
    push::register(registry);
    registry.module::<FirebaseNative>();
}
