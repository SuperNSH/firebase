use std::{ffi::c_void, ptr::null_mut, sync::OnceLock};

use objc2::rc::Retained;
use objc2_foundation::{NSBundle, NSString};

const KEYCHAIN_ENTITLEMENTS: [&str; 3] = [
    "application-identifier",
    "com.apple.application-identifier",
    "keychain-access-groups",
];

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecTaskCreateFromSelf(allocator: *const c_void) -> *mut c_void;
    fn SecTaskCopyValueForEntitlement(
        task: *mut c_void,
        entitlement: *const c_void,
        error: *mut *mut c_void,
    ) -> *mut c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: *const c_void);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Signing {
    pub(crate) bundled: bool,
    #[cfg_attr(not(nshfb_apple), allow(dead_code))]
    pub(crate) keychain: bool,
}

impl Signing {
    pub(crate) fn current() -> Self {
        static CURRENT: OnceLock<Signing> = OnceLock::new();
        *CURRENT.get_or_init(read)
    }

    #[cfg_attr(not(nshfb_apple), allow(dead_code))]
    pub(crate) fn allows(self, product: &str) -> bool {
        self.bundled && (self.keychain || !uses_keychain(product))
    }
}

#[cfg_attr(not(nshfb_apple), allow(dead_code))]
fn uses_keychain(product: &str) -> bool {
    matches!(
        product,
        "appCheck" | "installations" | "messaging" | "remote-config"
    )
}

#[cfg_attr(not(nshfb_apple), allow(dead_code))]
pub(crate) fn admits(name: &str, products: &[String]) -> bool {
    match name
        .strip_prefix("firebase.")
        .and_then(|rest| rest.split('.').next())
    {
        Some("core") => !products.is_empty(),
        Some(product) => products.iter().any(|listed| listed == product),
        None => false,
    }
}

fn read() -> Signing {
    let bundled = NSBundle::mainBundle()
        .bundleIdentifier()
        .is_some_and(|id| id.length() > 0);
    Signing {
        bundled,
        keychain: bundled && has_keychain(entitled),
    }
}

fn has_keychain(entitled: impl Fn(&str) -> bool) -> bool {
    KEYCHAIN_ENTITLEMENTS.iter().any(|name| entitled(name))
}

fn entitled(name: &str) -> bool {
    let key: Retained<NSString> = NSString::from_str(name);
    unsafe {
        let task = SecTaskCreateFromSelf(null_mut());
        if task.is_null() {
            return false;
        }
        let value = SecTaskCopyValueForEntitlement(
            task,
            Retained::as_ptr(&key).cast::<c_void>(),
            null_mut(),
        );
        CFRelease(task);
        if value.is_null() {
            return false;
        }
        CFRelease(value);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRODUCTS: [&str; 6] = [
        "analytics",
        "appCheck",
        "crashlytics",
        "installations",
        "messaging",
        "remote-config",
    ];

    fn listed(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn an_unbundled_process_gets_no_product() {
        for keychain in [false, true] {
            let signing = Signing {
                bundled: false,
                keychain,
            };
            for product in PRODUCTS {
                assert!(!signing.allows(product), "{product}");
            }
        }
    }

    #[test]
    fn a_bundle_without_a_keychain_entitlement_gets_only_keychain_free_products() {
        let signing = Signing {
            bundled: true,
            keychain: false,
        };
        let allowed: Vec<&str> = PRODUCTS
            .into_iter()
            .filter(|product| signing.allows(product))
            .collect();
        assert_eq!(allowed, ["analytics", "crashlytics"]);
    }

    #[test]
    fn a_signed_bundle_gets_every_product() {
        let signing = Signing {
            bundled: true,
            keychain: true,
        };
        for product in PRODUCTS {
            assert!(signing.allows(product), "{product}");
        }
    }

    #[test]
    fn any_one_keychain_entitlement_opens_the_keychain() {
        assert!(!has_keychain(|_| false));
        for wanted in KEYCHAIN_ENTITLEMENTS {
            assert!(has_keychain(|name| name == wanted), "{wanted}");
        }
        assert!(!has_keychain(
            |name| name == "com.apple.security.app-sandbox"
        ));
    }

    #[test]
    fn this_test_binary_is_unbundled_and_unentitled() {
        assert_eq!(
            Signing::current(),
            Signing {
                bundled: false,
                keychain: false,
            }
        );
        assert!(!entitled("keychain-access-groups"));
    }

    #[test]
    fn only_core_and_listed_products_reach_the_sdk() {
        let products = listed(&["analytics", "crashlytics"]);
        assert!(admits("firebase.core.configure", &products));
        assert!(admits("firebase.analytics.logEvent", &products));
        assert!(admits("firebase.crashlytics.log", &products));
        assert!(!admits("firebase.messaging.token", &products));
        assert!(!admits("firebase.installations.getId", &products));
        assert!(!admits("firebase.perf.startTrace", &products));
        assert!(!admits("analytics.logEvent", &products));
        assert!(!admits("firebase.core.configure", &[]));
    }
}
