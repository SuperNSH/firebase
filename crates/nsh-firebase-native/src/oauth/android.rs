use std::{future::Future, pin::Pin, time::Duration};

use nsh::{
    activity::{self, ActivityError, ActivityResult},
    jni::{
        JNIEnv,
        objects::{JObject, JValue},
    },
};
use nsh_core::prelude::*;
use tokio::sync::oneshot;

use super::{
    AuthSessionError, AuthSessionOutcome, AuthSessionRequest, expect_callback, wait_for_callback,
};

const EXTRA_SESSION: &str = "android.support.customtabs.extra.SESSION";
const EXTRA_EPHEMERAL: &str = "androidx.browser.customtabs.extra.ENABLE_EPHEMERAL_BROWSING";
// why: Android can deliver the tab's result before the redirect that closed it.
const LATE_CALLBACK: Duration = Duration::from_millis(1500);

type Started = Pin<Box<dyn Future<Output = Result<ActivityResult, ActivityError>> + Send>>;

pub(super) async fn run(
    _id: u64,
    request: &AuthSessionRequest,
    mut cancelled: oneshot::Receiver<()>,
) -> Result<AuthSessionOutcome, AuthSessionError> {
    let (url, ephemeral) = (request.url.clone(), request.ephemeral);
    let mut callback = expect_callback(request);
    let mut tab = nsh::with_env(|env| Ok(start(env, &url, ephemeral))).map_err(|error| {
        AuthSessionError::failed(format!("openAuthSession: no Java environment: {error}"))
    })??;
    tokio::select! {
        outcome = wait_for_callback(&mut callback, &mut cancelled) => outcome,
        answer = &mut tab => match answer {
            Err(ActivityError::NotFound) => Err(AuthSessionError::unavailable(
                "openAuthSession: no browser shows the sign-in page",
            )),
            Err(error @ (ActivityError::Failed(_) | ActivityError::NotStarted)) => {
                Err(not_started(&error))
            }
            _ => tokio::select! {
                outcome = wait_for_callback(&mut callback, &mut cancelled) => outcome,
                _ = timer(LATE_CALLBACK) => Ok(AuthSessionOutcome::Cancelled),
            },
        },
    }
}

fn not_started(error: &dyn std::error::Error) -> AuthSessionError {
    AuthSessionError::failed(format!(
        "openAuthSession: the browser cannot be started: {error}"
    ))
}

fn start(env: &mut JNIEnv<'_>, url: &str, ephemeral: bool) -> Result<Started, AuthSessionError> {
    let intent = tab_intent(env, url, ephemeral).map_err(|error| not_started(&error))?;
    Ok(Box::pin(activity::start_for_result(env, &intent)))
}

fn tab_intent<'local>(
    env: &mut JNIEnv<'local>,
    url: &str,
    ephemeral: bool,
) -> nsh::jni::errors::Result<JObject<'local>> {
    let action = env.new_string("android.intent.action.VIEW")?;
    let text = env.new_string(url)?;
    let uri = env
        .call_static_method(
            "android/net/Uri",
            "parse",
            "(Ljava/lang/String;)Landroid/net/Uri;",
            &[JValue::Object(&text)],
        )?
        .l()?;
    let intent = env.new_object(
        "android/content/Intent",
        "(Ljava/lang/String;Landroid/net/Uri;)V",
        &[JValue::Object(&action), JValue::Object(&uri)],
    )?;
    let browsable = env.new_string("android.intent.category.BROWSABLE")?;
    env.call_method(
        &intent,
        "addCategory",
        "(Ljava/lang/String;)Landroid/content/Intent;",
        &[JValue::Object(&browsable)],
    )?;
    let extras = env.new_object("android/os/Bundle", "()V", &[])?;
    let session = env.new_string(EXTRA_SESSION)?;
    env.call_method(
        &extras,
        "putBinder",
        "(Ljava/lang/String;Landroid/os/IBinder;)V",
        &[JValue::Object(&session), JValue::Object(&JObject::null())],
    )?;
    env.call_method(
        &intent,
        "putExtras",
        "(Landroid/os/Bundle;)Landroid/content/Intent;",
        &[JValue::Object(&extras)],
    )?;
    if ephemeral {
        let key = env.new_string(EXTRA_EPHEMERAL)?;
        env.call_method(
            &intent,
            "putExtra",
            "(Ljava/lang/String;Z)Landroid/content/Intent;",
            &[JValue::Object(&key), JValue::Bool(1)],
        )?;
    }
    Ok(intent)
}
