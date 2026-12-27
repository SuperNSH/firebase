#[path = "entitlements.rs"]
mod entitlements;

#[cfg(not(nshfb_apple))]
#[path = "unavailable.rs"]
mod unavailable;

#[cfg(not(nshfb_apple))]
pub(crate) use unavailable::{call, features, products};

#[cfg(nshfb_apple)]
pub(crate) use linked::{call, features, products, register};

#[cfg(not(nshfb_apple))]
pub(crate) fn register() {
    static WARNED: std::sync::Once = std::sync::Once::new();
    unavailable::register();
    if entitlements::Signing::current().bundled {
        WARNED.call_once(|| {
            log::warn!(
                "nsh-firebase-native: built without the Firebase SDKs for macOS; run nsh-firebase setup"
            );
        });
    }
}

#[cfg(nshfb_apple)]
mod linked {
    use std::{
        ffi::{CStr, CString, c_char},
        ptr::null_mut,
        sync::Once,
    };

    use nsh_firebase_core::{
        WireCall,
        wire_gen::{AuthAppleSignIn, AuthGameCenter, CoreConfigure},
    };
    use objc2::{MainThreadMarker, class, msg_send, rc::Retained, runtime::AnyObject};
    use objc2_foundation::{NSBundle, NSData, NSString};

    use super::entitlements::{Signing, admits};
    use crate::bridge::{NativeError, bridge, contained};

    type Complete = extern "C" fn(u64, bool, *const c_char);
    type Emit = extern "C" fn(*const c_char, *const c_char);

    const OPTIONS_KEY: &str = "NSHFirebaseOptions";
    const NO_REPLY: u64 = 0;
    const PRODUCTS: [(bool, &str); 6] = [
        (true, "installations"),
        (cfg!(nshfb_analytics), "analytics"),
        (cfg!(nshfb_app_check), "appCheck"),
        (cfg!(nshfb_crashlytics), "crashlytics"),
        (cfg!(nshfb_messaging), "messaging"),
        (cfg!(nshfb_remote_config), "remote-config"),
    ];

    unsafe extern "C" {
        fn nshfb_set_callbacks(complete: Complete, emit: Emit);
        fn nshfb_call(id: u64, name: *const c_char, json: *const c_char);
        #[cfg(nshfb_analytics)]
        fn nshfb_register_analytics();
        #[cfg(nshfb_app_check)]
        fn nshfb_register_app_check();
        #[cfg(nshfb_crashlytics)]
        fn nshfb_register_crashlytics();
        #[cfg(nshfb_messaging)]
        fn nshfb_register_messaging();
        #[cfg(nshfb_auth_ui)]
        fn nshfb_register_auth_ui();
        #[cfg(nshfb_remote_config)]
        fn nshfb_register_remote_config();
    }

    pub(crate) fn register() {
        static STARTED: Once = Once::new();
        if MainThreadMarker::new().is_none() || products().is_empty() {
            return;
        }
        STARTED.call_once(|| {
            #[cfg(nshfb_messaging)]
            apns::attach();
            if let Some(options) = bundled_options() {
                let _ = call(
                    NO_REPLY,
                    CoreConfigure::NAME,
                    &format!(r#"{{"options":{options}}}"#),
                );
            }
        });
    }

    pub(crate) fn products() -> Vec<String> {
        let signing = Signing::current();
        PRODUCTS
            .iter()
            .filter(|(linked, name)| *linked && signing.allows(name))
            .map(|(_, name)| (*name).to_owned())
            .collect()
    }

    pub(crate) fn features() -> Vec<String> {
        if cfg!(nshfb_auth_ui) && Signing::current().bundled {
            vec!["auth-ui".to_owned()]
        } else {
            Vec::new()
        }
    }

    pub(crate) fn call(id: u64, name: &str, json: &str) -> Result<(), NativeError> {
        let sheet = [AuthAppleSignIn::NAME, AuthGameCenter::NAME].contains(&name);
        let admitted = if sheet {
            !features().is_empty()
        } else {
            admits(name, &products())
        };
        if !admitted {
            return Err(NativeError::unavailable());
        }
        let (Ok(name), Ok(json)) = (CString::new(name), CString::new(json)) else {
            return Err(NativeError::invalid(
                "a call's name and arguments hold no NUL",
            ));
        };
        #[cfg(nshfb_messaging)]
        apns::attach();
        install();
        unsafe { nshfb_call(id, name.as_ptr(), json.as_ptr()) };
        Ok(())
    }

    fn install() {
        static INSTALLED: Once = Once::new();
        INSTALLED.call_once(|| {
            unsafe { nshfb_set_callbacks(on_complete, on_event) };
            #[cfg(nshfb_analytics)]
            if Signing::current().allows("analytics") {
                unsafe { nshfb_register_analytics() };
            }
            #[cfg(nshfb_app_check)]
            if Signing::current().allows("appCheck") {
                unsafe { nshfb_register_app_check() };
            }
            #[cfg(nshfb_crashlytics)]
            if Signing::current().allows("crashlytics") {
                unsafe { nshfb_register_crashlytics() };
            }
            #[cfg(nshfb_messaging)]
            if Signing::current().allows("messaging") {
                unsafe { nshfb_register_messaging() };
            }
            #[cfg(nshfb_auth_ui)]
            if Signing::current().bundled {
                unsafe { nshfb_register_auth_ui() };
            }
            #[cfg(nshfb_remote_config)]
            if Signing::current().allows("remote-config") {
                unsafe { nshfb_register_remote_config() };
            }
        });
    }

    fn bundled_options() -> Option<String> {
        let key = NSString::from_str(OPTIONS_KEY);
        let bundle = NSBundle::mainBundle();
        let options: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*bundle, objectForInfoDictionaryKey: &*key] };
        let options = options?;
        json_text(&options)
    }

    fn json_text(object: &AnyObject) -> Option<String> {
        let json = class!(NSJSONSerialization);
        let data: Option<Retained<NSData>> = unsafe {
            let valid: bool = msg_send![json, isValidJSONObject: object];
            if !valid {
                return None;
            }
            let no_error = null_mut::<*mut AnyObject>();
            msg_send![json, dataWithJSONObject: object, options: 0usize, error: no_error]
        };
        String::from_utf8(data?.to_vec()).ok()
    }

    extern "C" fn on_complete(id: u64, ok: bool, json: *const c_char) {
        contained(|| bridge().complete(id, ok, owned(json)));
    }

    extern "C" fn on_event(name: *const c_char, json: *const c_char) {
        contained(|| bridge().emit(owned(name), owned(json)));
    }

    fn owned(text: *const c_char) -> String {
        if text.is_null() {
            return String::new();
        }
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    }

    #[cfg(nshfb_messaging)]
    mod apns {
        use std::{
            ffi::{CString, c_char},
            sync::atomic::{AtomicBool, Ordering},
        };

        use objc2::{
            MainThreadMarker,
            ffi::class_addMethod,
            msg_send,
            rc::Retained,
            runtime::{AnyClass, AnyObject, Imp, Sel},
            sel,
        };
        use objc2_foundation::{NSData, NSError};

        use super::{Signing, json_text};
        use crate::bridge::contained;

        type Handler = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject);

        unsafe extern "C" {
            fn nshfb_push_token(bytes: *const u8, count: usize);
            fn nshfb_push_registration_failed(reason: *const c_char);
            fn nshfb_push_received(payload: *const c_char);
        }

        static ATTACHED: AtomicBool = AtomicBool::new(false);

        pub(super) fn attach() {
            if ATTACHED.load(Ordering::Relaxed)
                || MainThreadMarker::new().is_none()
                || !Signing::current().allows("messaging")
            {
                return;
            }
            let Some(application) = AnyClass::get(c"NSApplication") else {
                return;
            };
            let delegate: Option<Retained<AnyObject>> = unsafe {
                let app: Option<Retained<AnyObject>> = msg_send![application, sharedApplication];
                match app {
                    Some(app) => msg_send![&*app, delegate],
                    None => None,
                }
            };
            let Some(delegate) = delegate else {
                return;
            };
            let class = delegate.class();
            let handlers: [(Sel, Handler); 3] = [
                (
                    sel!(application:didRegisterForRemoteNotificationsWithDeviceToken:),
                    registered,
                ),
                (
                    sel!(application:didFailToRegisterForRemoteNotificationsWithError:),
                    failed,
                ),
                (sel!(application:didReceiveRemoteNotification:), received),
            ];
            for (selector, handler) in handlers {
                add(class, selector, handler);
            }
            ATTACHED.store(true, Ordering::Relaxed);
        }

        fn add(class: &AnyClass, selector: Sel, handler: Handler) {
            let added = unsafe {
                let imp = std::mem::transmute::<Handler, Imp>(handler);
                let class = (class as *const AnyClass).cast_mut();
                class_addMethod(class, selector, imp, c"v@:@@".as_ptr())
            };
            if !added.as_bool() {
                log::warn!(
                    "nsh-firebase-native: the app delegate already answers {}; APNs reaches Firebase only through it",
                    selector.name().to_string_lossy()
                );
            }
        }

        extern "C-unwind" fn registered(
            _: *mut AnyObject,
            _: Sel,
            _: *mut AnyObject,
            token: *mut AnyObject,
        ) {
            contained(|| {
                let token = unsafe { token.cast::<NSData>().as_ref() };
                let Some(token) = token else {
                    return;
                };
                let bytes = token.to_vec();
                unsafe { nshfb_push_token(bytes.as_ptr(), bytes.len()) };
            });
        }

        extern "C-unwind" fn failed(
            _: *mut AnyObject,
            _: Sel,
            _: *mut AnyObject,
            error: *mut AnyObject,
        ) {
            contained(|| {
                let reason = match unsafe { error.cast::<NSError>().as_ref() } {
                    Some(error) => error.localizedDescription().to_string(),
                    None => "the system did not register the app".to_owned(),
                };
                if let Ok(reason) = CString::new(reason) {
                    unsafe { nshfb_push_registration_failed(reason.as_ptr()) };
                }
            });
        }

        extern "C-unwind" fn received(
            _: *mut AnyObject,
            _: Sel,
            _: *mut AnyObject,
            user_info: *mut AnyObject,
        ) {
            contained(|| {
                let payload = unsafe { user_info.as_ref() }
                    .and_then(json_text)
                    .and_then(|json| CString::new(json).ok());
                if let Some(payload) = payload {
                    unsafe { nshfb_push_received(payload.as_ptr()) };
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unbundled_process_lists_nothing_and_reaches_no_sdk() {
        register();
        assert!(products().is_empty());
        assert!(features().is_empty());
        for (name, _) in nsh_firebase_core::wire_gen::CALLS {
            let error = call(1, name, "{}").unwrap_err();
            assert_eq!(error.code, "core/unavailable", "{name}");
        }
    }
}
