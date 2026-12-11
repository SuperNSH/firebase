use std::{
    ffi::c_void,
    sync::{Arc, Once, OnceLock},
};

use jni::{
    JNIEnv, JavaVM, NativeMethod,
    errors::Result,
    objects::{GlobalRef, JClass, JObject, JString, JValue},
};
use nsh_extra::push::{
    self, BackgroundCompletion, DeviceToken, PushEvent, PushProvider, RemoteNotification,
};
use serde_json::Value as JsonValue;

use crate::bridge::contained;

const CLASS: &str = "dev.nsh.firebase.messaging.PushBridge";
const LOCAL_REFERENCES: i32 = 16;

pub(super) fn install() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        if with_class(bind).is_none() {
            log::warn!("nsh-firebase-native: the Android library has no push bridge");
            return;
        }
        let provider: Arc<dyn PushProvider> = Arc::new(Firebase);
        push::set_provider(Some(provider));
        push::on_event(observe);
        let attached = with_class(|env, class, context| {
            env.call_static_method(
                class,
                "attach",
                "(Landroid/content/Context;)V",
                &[JValue::Object(context)],
            )?
            .v()
        });
        if attached.is_none() {
            log::warn!("nsh-firebase-native: the push bridge did not attach");
        }
    });
}

struct Firebase;

impl PushProvider for Firebase {
    fn register(&self) {
        let asked =
            with_class(|env, class, _| env.call_static_method(class, "register", "()V", &[])?.v());
        if asked.is_none() {
            push::provide_registration_failure("the Firebase push bridge did not answer");
        }
    }
}

fn bind(env: &mut JNIEnv, class: &JClass, _: &JObject) -> Result<()> {
    env.register_native_methods(
        class,
        &[
            native(
                "provideToken",
                "(Ljava/lang/String;)V",
                provide_token as *mut c_void,
            ),
            native(
                "provideFailure",
                "(Ljava/lang/String;)V",
                provide_failure as *mut c_void,
            ),
            native(
                "provideNotification",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                provide_notification as *mut c_void,
            ),
            native(
                "provideBackground",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                provide_background as *mut c_void,
            ),
        ],
    )
}

fn native(name: &str, sig: &str, fn_ptr: *mut c_void) -> NativeMethod {
    NativeMethod {
        name: name.into(),
        sig: sig.into(),
        fn_ptr,
    }
}

fn observe(event: &PushEvent<'_>) {
    let PushEvent::Press(notification) = event else {
        return;
    };
    let payload = notification.payload.to_string();
    let pressed = with_class(|env, class, _| {
        let payload = env.new_string(&payload)?;
        env.call_static_method(
            class,
            "pressed",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&payload)],
        )?
        .v()
    });
    if pressed.is_none() {
        log::warn!("nsh-firebase-native: a notification press did not reach Firebase");
    }
}

fn finished(id: &str) {
    let told = with_class(|env, class, _| {
        let id = env.new_string(id)?;
        env.call_static_method(
            class,
            "finished",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&id)],
        )?
        .v()
    });
    if told.is_none() {
        log::warn!("nsh-firebase-native: a background delivery's end did not reach Firebase");
    }
}

extern "system" fn provide_token(mut env: JNIEnv, _: JClass, token: JString) {
    contained(|| {
        if let Some(token) = text(&mut env, &token).filter(|token| !token.is_empty()) {
            push::provide_token(DeviceToken::from_string(token));
        }
    });
}

extern "system" fn provide_failure(mut env: JNIEnv, _: JClass, reason: JString) {
    contained(|| {
        push::provide_registration_failure(&text(&mut env, &reason).unwrap_or_default());
    });
}

extern "system" fn provide_notification(mut env: JNIEnv, _: JClass, id: JString, data: JString) {
    contained(|| {
        let id = text(&mut env, &id).unwrap_or_default();
        let payload = json(&mut env, &data);
        let _ = push::provide_notification(RemoteNotification::new(id, "", payload));
    });
}

extern "system" fn provide_background(mut env: JNIEnv, _: JClass, id: JString, payload: JString) {
    contained(|| {
        let id = text(&mut env, &id).unwrap_or_default();
        let payload = json(&mut env, &payload);
        let completion = BackgroundCompletion::new(move |_| finished(&id));
        push::provide_background(RemoteNotification::new("", "", payload), completion);
    });
}

fn text(env: &mut JNIEnv, value: &JString) -> Option<String> {
    if value.is_null() {
        return None;
    }
    env.get_string(value).ok().map(Into::into)
}

fn json(env: &mut JNIEnv, value: &JString) -> JsonValue {
    text(env, value)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(JsonValue::Null)
}

fn with_class<T>(work: impl FnOnce(&mut JNIEnv, &JClass, &JObject) -> Result<T>) -> Option<T> {
    let android = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(android.vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let context = unsafe { JObject::from_raw(android.context().cast()) };
    let result = env.with_local_frame(LOCAL_REFERENCES, |env| {
        let class = class(env, &context)?;
        work(env, <&JClass>::from(class.as_obj()), &context)
    });
    if result.is_err() {
        let _ = env.exception_clear();
    }
    result.ok()
}

fn class(env: &mut JNIEnv, context: &JObject) -> Result<&'static GlobalRef> {
    static LOADED: OnceLock<GlobalRef> = OnceLock::new();
    if let Some(class) = LOADED.get() {
        return Ok(class);
    }
    let loader = env
        .call_method(context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let name = env.new_string(CLASS)?;
    let class = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?;
    let class = env.new_global_ref(class)?;
    Ok(LOADED.get_or_init(|| class))
}
