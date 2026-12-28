use std::{ffi::c_void, sync::OnceLock};

use jni::{
    JNIEnv, JavaVM, NativeMethod,
    errors::Result,
    objects::{GlobalRef, JByteArray, JClass, JObject, JObjectArray, JString, JValue},
    sys::{JNI_TRUE, jboolean, jint, jlong},
};
use nsh_core::prelude::{run_on_main_thread, spawn, try_os};

use crate::{
    bridge::{NativeError, bridge, contained},
    identity::Identity,
};

const BRIDGE: &str = "dev.nsh.firebase.NshFirebaseBridge";
const LOCAL_REFERENCES: i32 = 24;
const GET_SIGNATURES: jint = 0x40;

pub(crate) fn register() {}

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
            .filter(|name| is_wanted(name))
            .map(str::to_owned)
            .collect()
        })
        .clone()
}

fn is_wanted(product: &str) -> bool {
    [
        ("installations", true),
        ("analytics", cfg!(feature = "analytics")),
        ("appCheck", cfg!(feature = "app-check")),
        ("appDistribution", cfg!(feature = "app-distribution")),
        ("crashlytics", cfg!(feature = "crashlytics")),
        ("inAppMessaging", cfg!(feature = "in-app-messaging")),
        ("messaging", cfg!(feature = "messaging")),
        ("perf", cfg!(feature = "perf")),
        (
            "phoneNumberVerification",
            cfg!(feature = "phone-number-verification"),
        ),
        ("remote-config", cfg!(feature = "remote-config")),
    ]
    .contains(&(product, true))
}

pub(crate) fn features() -> Vec<String> {
    static FEATURES: OnceLock<Vec<String>> = OnceLock::new();
    FEATURES
        .get_or_init(|| {
            [
                (
                    cfg!(feature = "auth-ui"),
                    "auth-ui",
                    "androidx.credentials.CredentialManager",
                ),
                (
                    cfg!(feature = "phone-auth"),
                    "phone-auth",
                    "com.google.firebase.auth.PhoneAuthProvider",
                ),
            ]
            .into_iter()
            .filter(|(wanted, _, class)| *wanted && has_class(class))
            .map(|(_, name, _)| name.to_owned())
            .collect()
        })
        .clone()
}

fn has_class(name: &str) -> bool {
    with_context(|env, context| load_class(env, context, name).map(|_| ())).is_some()
}

pub(crate) fn identity() -> Identity {
    static IDENTITY: OnceLock<Identity> = OnceLock::new();
    IDENTITY
        .get_or_init(|| Identity {
            application_id: with_context(package_name),
            signing_sha1: with_context(signing_sha1),
        })
        .clone()
}

fn package_name(env: &mut JNIEnv, context: &JObject) -> Result<String> {
    let name = env
        .call_method(context, "getPackageName", "()Ljava/lang/String;", &[])?
        .l()?;
    Ok(env.get_string(&JString::from(name))?.into())
}

fn signing_sha1(env: &mut JNIEnv, context: &JObject) -> Result<String> {
    let name = env
        .call_method(context, "getPackageName", "()Ljava/lang/String;", &[])?
        .l()?;
    let packages = env
        .call_method(
            context,
            "getPackageManager",
            "()Landroid/content/pm/PackageManager;",
            &[],
        )?
        .l()?;
    let package = env
        .call_method(
            &packages,
            "getPackageInfo",
            "(Ljava/lang/String;I)Landroid/content/pm/PackageInfo;",
            &[JValue::Object(&name), JValue::Int(GET_SIGNATURES)],
        )?
        .l()?;
    let signatures = env
        .get_field(&package, "signatures", "[Landroid/content/pm/Signature;")?
        .l()?;
    let signature = env.get_object_array_element(JObjectArray::from(signatures), 0)?;
    let certificate = env
        .call_method(&signature, "toByteArray", "()[B", &[])?
        .l()?;
    let algorithm = env.new_string("SHA-1")?;
    let digest = env
        .call_static_method(
            "java/security/MessageDigest",
            "getInstance",
            "(Ljava/lang/String;)Ljava/security/MessageDigest;",
            &[JValue::Object(&algorithm)],
        )?
        .l()?;
    let hash = env
        .call_method(&digest, "digest", "([B)[B", &[JValue::Object(&certificate)])?
        .l()?;
    let bytes = env.convert_byte_array(JByteArray::from(hash))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02X}")).collect())
}

pub(crate) fn call(id: u64, name: &str, json: &str) -> std::result::Result<(), NativeError> {
    if try_os().is_none() {
        return deliver(id, name, json);
    }
    let (name, json) = (name.to_owned(), json.to_owned());
    let delivered = run_on_main_thread(move || deliver(id, &name, &json));
    spawn(async move {
        let error = match delivered.await {
            Ok(Ok(())) => return,
            Ok(Err(error)) => error,
            Err(_) => NativeError::host("the native call never started"),
        };
        bridge().fail(id, error);
    });
    Ok(())
}

fn deliver(id: u64, name: &str, json: &str) -> std::result::Result<(), NativeError> {
    with_bridge(|env, bridge, context| {
        let activity = nsh::presenting_activity(env)?;
        let context = activity
            .as_ref()
            .map_or(context, |activity| activity.as_obj());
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
    with_context(|env, context| {
        let bridge = bridge_class(env, context)?;
        work(env, <&JClass>::from(bridge.as_obj()), context)
    })
}

fn with_context<T>(work: impl FnOnce(&mut JNIEnv, &JObject) -> Result<T>) -> Option<T> {
    let android = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(android.vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let context = unsafe { JObject::from_raw(android.context().cast()) };
    let result = env.with_local_frame(LOCAL_REFERENCES, |env| work(env, &context));
    if result.is_err() {
        let _ = env.exception_clear();
    }
    result.ok()
}

fn load_class<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject,
    name: &str,
) -> Result<JObject<'local>> {
    let loader = env
        .call_method(context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let name = env.new_string(name)?;
    env.call_method(
        &loader,
        "loadClass",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        &[JValue::Object(&name)],
    )?
    .l()
}

fn bridge_class(env: &mut JNIEnv, context: &JObject) -> Result<&'static GlobalRef> {
    static CLASS: OnceLock<GlobalRef> = OnceLock::new();
    if let Some(class) = CLASS.get() {
        return Ok(class);
    }
    let class = load_class(env, context, BRIDGE)?;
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
    contained(|| {
        if let Ok(json) = env.get_string(&json) {
            bridge().complete(id as u64, ok == JNI_TRUE, json.into());
        }
    });
}

extern "system" fn on_event(mut env: JNIEnv, _class: JClass, name: JString, json: JString) {
    contained(|| {
        let name: Option<String> = env.get_string(&name).ok().map(Into::into);
        let json: Option<String> = env.get_string(&json).ok().map(Into::into);
        if let (Some(name), Some(json)) = (name, json) {
            bridge().emit(name, json);
        }
    });
}
