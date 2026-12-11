#[cfg(all(target_os = "ios", nshfb_phone_auth))]
mod ios {
    use std::{
        ffi::{CString, c_char},
        sync::Once,
    };

    use nsh_platform_ios::{ApplicationEvent, on_application_event};
    use objc2::MainThreadMarker;

    use crate::bridge::contained;

    unsafe extern "C" {
        fn nshfb_phone_auth_apns_token(bytes: *const u8, count: usize);
        fn nshfb_phone_auth_notification(payload: *const c_char);
    }

    pub(super) fn register() {
        static OBSERVED: Once = Once::new();
        if MainThreadMarker::new().is_none() {
            return;
        }
        OBSERVED.call_once(|| {
            on_application_event(|event| contained(|| forward(event)));
        });
    }

    fn forward(event: &ApplicationEvent<'_>) {
        match event {
            ApplicationEvent::RegisteredForRemoteNotifications { device_token, .. } => {
                let (bytes, count) = (device_token.as_ptr(), device_token.len());
                unsafe { nshfb_phone_auth_apns_token(bytes, count) };
            }
            ApplicationEvent::RemoteNotification { user_info, .. } => {
                if let Ok(payload) = CString::new(user_info.to_json().to_string()) {
                    unsafe { nshfb_phone_auth_notification(payload.as_ptr()) };
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn register() {
    #[cfg(all(target_os = "ios", nshfb_phone_auth))]
    ios::register();
}
