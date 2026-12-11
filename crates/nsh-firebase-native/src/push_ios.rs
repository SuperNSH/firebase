use std::{
    ffi::{CString, c_char},
    sync::{Arc, Once},
};

use nsh_extra::push::{
    self, BackgroundCompletion, BackgroundResult, ForegroundPresentation, PresentationDecider,
    PushEvent, RemoteNotification,
};
use objc2::MainThreadMarker;
use serde_json::Value as JsonValue;

use super::{Held, is_fcm, shown};
use crate::bridge::contained;

type Finish = extern "C" fn(u64, u8);

const NEW_DATA: u8 = 0;
const NO_DATA: u8 = 1;
const FAILED: u8 = 2;

unsafe extern "C" {
    fn nshfb_push_attach(finish: Finish);
    fn nshfb_push_token(bytes: *const u8, count: usize);
    fn nshfb_push_registration_failed(reason: *const c_char);
    fn nshfb_push_notification(payload: *const c_char);
    fn nshfb_push_presentation(payload: *const c_char) -> u8;
    fn nshfb_push_background(payload: *const c_char, token: u64);
    fn nshfb_push_pressed(id: *const c_char, payload: *const c_char);
}

static HELD: Held<BackgroundCompletion> = Held::new();

pub(super) fn install() {
    static STARTED: Once = Once::new();
    if MainThreadMarker::new().is_none() {
        return;
    }
    STARTED.call_once(|| {
        unsafe { nshfb_push_attach(finished) };
        push::on_event(observe);
        let decider: PresentationDecider = Arc::new(decide);
        push::set_foreground_presentation_decider(Some(decider));
    });
}

fn observe(event: &PushEvent<'_>) {
    match event {
        PushEvent::Token(token) => {
            let bytes = token.as_bytes();
            unsafe { nshfb_push_token(bytes.as_ptr(), bytes.len()) };
        }
        PushEvent::RegistrationFailed(error) => {
            if let Some(reason) = c_text(&error.message) {
                unsafe { nshfb_push_registration_failed(reason.as_ptr()) };
            }
        }
        PushEvent::Notification(notification) => {
            if let Some(payload) = c_json(&notification.payload) {
                unsafe { nshfb_push_notification(payload.as_ptr()) };
            }
        }
        PushEvent::Background {
            notification,
            completion,
        } => {
            let token = HELD.hold(BackgroundCompletion::clone(completion));
            match c_json(&notification.payload) {
                Some(payload) => unsafe { nshfb_push_background(payload.as_ptr(), token) },
                None => finished(token, FAILED),
            }
        }
        PushEvent::Press(notification) => {
            if let (Some(id), Some(payload)) =
                (c_text(&notification.id), c_json(&notification.payload))
            {
                unsafe { nshfb_push_pressed(id.as_ptr(), payload.as_ptr()) };
            }
        }
        _ => {}
    }
}

fn decide(
    notification: &RemoteNotification,
    given: ForegroundPresentation,
) -> ForegroundPresentation {
    if !is_fcm(&notification.payload) {
        return given;
    }
    let Some(payload) = c_json(&notification.payload) else {
        return given;
    };
    let [banner, list, sound, badge] = shown(unsafe { nshfb_push_presentation(payload.as_ptr()) });
    given.banner(banner).list(list).sound(sound).badge(badge)
}

extern "C" fn finished(token: u64, code: u8) {
    contained(|| {
        if let Some(completion) = HELD.take(token) {
            completion.set_result(match code {
                NEW_DATA => BackgroundResult::NewData,
                NO_DATA => BackgroundResult::NoData,
                _ => BackgroundResult::Failed,
            });
        }
    });
}

fn c_text(text: &str) -> Option<CString> {
    CString::new(text).ok()
}

fn c_json(value: &JsonValue) -> Option<CString> {
    CString::new(serde_json::to_string(value).ok()?).ok()
}
