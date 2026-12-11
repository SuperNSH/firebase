use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::OnceLock,
};

use jni::{
    JNIEnv, JavaVM, NativeMethod,
    errors::Result,
    objects::{GlobalRef, JClass, JObject, JString, JValue},
    sys::{JNI_TRUE, jboolean, jlong},
};

use crate::bridge::{self, NativeError};

const BRIDGE: &str = "dev.nsh.firebase.NshFirebaseBridge";
const LOCAL_REFERENCES: i32 = 16;

pub(crate) fn products() -> Vec<String> {
    static PRODUCTS: OnceLock<Vec<String>> = OnceLock::new();
    PRODUCTS
        .get_or_init(|| {
            with_bridge(|env, bridge, _| {
                let names = env
                    .call_static_method(bridge, "products", "()Ljava/lang/String;", &[])?
                    .l()?;
                let names: String = env.get_string(&JString::from(names))?.into();
                Ok(names)
            })
            .unwrap_or_default()
            .split(',')
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect()
        })
        .clone()
}

pub(crate) fn call(id: u64, name: &str, json: &str) -> std::result::Result<(), NativeError> {
    with_bridge(|env, bridge, context| {
        let name = env.new_string(name)?;
        let json = env.new_string(json)?;
        env.call_static_method(
            bridge,
            "call",
            "(Landroid/content/Context;JLjava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(context),
                JValue::Long(id as jlong),
                JValue::Object(&name),
                JValue::Object(&json),
            ],
        )?
        .v()
    })
    .ok_or_else(NativeError::unavailable)
}

fn with_bridge<T>(work: impl FnOnce(&mut JNIEnv, &JClass, &JObject) -> Result<T>) -> Option<T> {
    let android = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(android.vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let context = unsafe { JObject::from_raw(android.context().cast()) };
    let result = env.with_local_frame(LOCAL_REFERENCES, |env| {
        let bridge = bridge_class(env, &context)?;
        work(env, <&JClass>::from(bridge.as_obj()), &context)
    });
    if result.is_err() {
        let _ = env.exception_clear();
    }
    result.ok()
}

fn bridge_class(env: &mut JNIEnv, context: &JObject) -> Result<&'static GlobalRef> {
    static CLASS: OnceLock<GlobalRef> = OnceLock::new();
    if let Some(class) = CLASS.get() {
        return Ok(class);
    }
    let loader = env
        .call_method(context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let name = env.new_string(BRIDGE)?;
    let class = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?;
    env.register_native_methods(
        <&JClass>::from(&class),
        &[
            NativeMethod {
                name: "complete".into(),
                sig: "(JZLjava/lang/String;)V".into(),
                fn_ptr: on_complete as *mut c_void,
            },
            NativeMethod {
                name: "emit".into(),
                sig: "(Ljava/lang/String;Ljava/lang/String;)V".into(),
                fn_ptr: on_event as *mut c_void,
            },
        ],
    )?;
    let class = env.new_global_ref(class)?;
    Ok(CLASS.get_or_init(|| class))
}

extern "system" fn on_complete(
    mut env: JNIEnv,
    _class: JClass,
    id: jlong,
    ok: jboolean,
    json: JString,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if let Ok(json) = env.get_string(&json) {
            bridge::complete(id as u64, ok == JNI_TRUE, json.into());
        }
    }));
}

extern "system" fn on_event(mut env: JNIEnv, _class: JClass, name: JString, json: JString) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let name: Option<String> = env.get_string(&name).ok().map(Into::into);
        let json: Option<String> = env.get_string(&json).ok().map(Into::into);
        if let (Some(name), Some(json)) = (name, json) {
            bridge::emit(name, json);
        }
    }));
}
