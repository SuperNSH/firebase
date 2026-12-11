use std::{
    ffi::{CStr, CString, c_char},
    ptr::null_mut,
    sync::Once,
};

use nsh_firebase_core::{WireCall, wire_gen::CoreConfigure};
use objc2::{MainThreadMarker, class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSBundle, NSData, NSString};

use crate::bridge::{NativeError, bridge, contained};

type Complete = extern "C" fn(u64, bool, *const c_char);
type Emit = extern "C" fn(*const c_char, *const c_char);

const OPTIONS_KEY: &str = "NSHFirebaseOptions";
const NO_REPLY: u64 = 0;

unsafe extern "C" {
    fn nshfb_set_callbacks(complete: Complete, emit: Emit);
    fn nshfb_call(id: u64, name: *const c_char, json: *const c_char);
    #[cfg(nshfb_analytics)]
    fn nshfb_register_analytics();
    #[cfg(nshfb_app_check)]
    fn nshfb_register_app_check();
    #[cfg(nshfb_app_distribution)]
    fn nshfb_register_app_distribution();
    #[cfg(nshfb_auth_ui)]
    fn nshfb_register_auth_ui();
    #[cfg(nshfb_crashlytics)]
    fn nshfb_register_crashlytics();
    #[cfg(nshfb_in_app_messaging)]
    fn nshfb_register_in_app_messaging();
    #[cfg(nshfb_messaging)]
    fn nshfb_register_messaging();
    #[cfg(nshfb_perf)]
    fn nshfb_register_perf();
    #[cfg(nshfb_phone_auth)]
    fn nshfb_register_phone_auth();
    #[cfg(nshfb_remote_config)]
    fn nshfb_register_remote_config();
}

pub(crate) fn register() {
    static STARTED: Once = Once::new();
    if MainThreadMarker::new().is_none() {
        return;
    }
    STARTED.call_once(|| {
        if let Some(options) = bundled_options() {
            let _ = call(
                NO_REPLY,
                CoreConfigure::NAME,
                &format!(r#"{{"options":{options}}}"#),
            );
        }
    });
}

fn bundled_options() -> Option<String> {
    let key = NSString::from_str(OPTIONS_KEY);
    let bundle = NSBundle::mainBundle();
    let data: Option<Retained<NSData>> = unsafe {
        let options: Option<Retained<AnyObject>> =
            msg_send![&*bundle, objectForInfoDictionaryKey: &*key];
        let options = options?;
        let json = class!(NSJSONSerialization);
        let valid: bool = msg_send![json, isValidJSONObject: &*options];
        if !valid {
            return None;
        }
        let no_error = null_mut::<*mut AnyObject>();
        msg_send![json, dataWithJSONObject: &*options, options: 0usize, error: no_error]
    };
    String::from_utf8(data?.to_vec()).ok()
}

pub(crate) fn products() -> Vec<String> {
    listed(&[
        (true, "installations"),
        (cfg!(nshfb_analytics), "analytics"),
        (cfg!(nshfb_app_check), "appCheck"),
        (cfg!(nshfb_app_distribution), "appDistribution"),
        (cfg!(nshfb_crashlytics), "crashlytics"),
        (cfg!(nshfb_in_app_messaging), "inAppMessaging"),
        (cfg!(nshfb_messaging), "messaging"),
        (cfg!(nshfb_perf), "perf"),
        (cfg!(nshfb_remote_config), "remote-config"),
    ])
}

pub(crate) fn features() -> Vec<String> {
    listed(&[
        (cfg!(nshfb_auth_ui), "auth-ui"),
        (cfg!(nshfb_phone_auth), "phone-auth"),
    ])
}

fn listed(names: &[(bool, &str)]) -> Vec<String> {
    names
        .iter()
        .filter(|(linked, _)| *linked)
        .map(|(_, name)| (*name).to_owned())
        .collect()
}

pub(crate) fn call(id: u64, name: &str, json: &str) -> Result<(), NativeError> {
    let (Ok(name), Ok(json)) = (CString::new(name), CString::new(json)) else {
        return Err(NativeError::invalid(
            "a call's name and arguments hold no NUL",
        ));
    };
    install();
    unsafe { nshfb_call(id, name.as_ptr(), json.as_ptr()) };
    Ok(())
}

fn install() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| unsafe {
        nshfb_set_callbacks(on_complete, on_event);
        #[cfg(nshfb_analytics)]
        nshfb_register_analytics();
        #[cfg(nshfb_app_check)]
        nshfb_register_app_check();
        #[cfg(nshfb_app_distribution)]
        nshfb_register_app_distribution();
        #[cfg(nshfb_auth_ui)]
        nshfb_register_auth_ui();
        #[cfg(nshfb_crashlytics)]
        nshfb_register_crashlytics();
        #[cfg(nshfb_in_app_messaging)]
        nshfb_register_in_app_messaging();
        #[cfg(nshfb_messaging)]
        nshfb_register_messaging();
        #[cfg(nshfb_perf)]
        nshfb_register_perf();
        #[cfg(nshfb_phone_auth)]
        nshfb_register_phone_auth();
        #[cfg(nshfb_remote_config)]
        nshfb_register_remote_config();
    });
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
