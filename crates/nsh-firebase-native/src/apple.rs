use std::{
    ffi::{CStr, CString, c_char},
    panic::catch_unwind,
    sync::Once,
};

use crate::bridge::{self, NativeError};

type Complete = extern "C" fn(u64, bool, *const c_char);
type Emit = extern "C" fn(*const c_char, *const c_char);

unsafe extern "C" {
    fn nshfb_set_callbacks(complete: Complete, emit: Emit);
    fn nshfb_call(id: u64, name: *const c_char, json: *const c_char);
    #[cfg(feature = "analytics")]
    fn nshfb_register_analytics();
    #[cfg(feature = "crashlytics")]
    fn nshfb_register_crashlytics();
    #[cfg(feature = "messaging")]
    fn nshfb_register_messaging();
}

pub(crate) fn products() -> Vec<String> {
    let mut products = vec!["installations".to_owned()];
    for (linked, name) in [
        (cfg!(feature = "analytics"), "analytics"),
        (cfg!(feature = "crashlytics"), "crashlytics"),
        (cfg!(feature = "messaging"), "messaging"),
    ] {
        if linked {
            products.push(name.to_owned());
        }
    }
    products
}

pub(crate) fn call(id: u64, name: &str, json: &str) -> Result<(), NativeError> {
    let (Ok(name), Ok(json)) = (CString::new(name), CString::new(json)) else {
        return Err(NativeError::new(
            "core/invalid-argument",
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
        #[cfg(feature = "analytics")]
        nshfb_register_analytics();
        #[cfg(feature = "crashlytics")]
        nshfb_register_crashlytics();
        #[cfg(feature = "messaging")]
        nshfb_register_messaging();
    });
}

extern "C" fn on_complete(id: u64, ok: bool, json: *const c_char) {
    let _ = catch_unwind(|| bridge::complete(id, ok, owned(json)));
}

extern "C" fn on_event(name: *const c_char, json: *const c_char) {
    let _ = catch_unwind(|| bridge::emit(owned(name), owned(json)));
}

fn owned(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}
