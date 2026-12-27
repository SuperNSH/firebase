use std::sync::atomic::{AtomicU64, Ordering};

use nsh_firebase_core::{
    WireCall,
    wire_gen::{AuthOpenSession, AuthOpenSessionArgs},
};
use serde_json::json;

use crate::{
    bridge::{NativeError, Reply, arguments},
    oauth::{
        AuthSessionError, AuthSessionOutcome, AuthSessionRequest, UNAVAILABLE, close_auth_session,
        open_auth_session,
    },
};

#[cfg(target_os = "android")]
use android::claimed;
#[cfg(target_os = "macos")]
use apple::claimed;

static LATEST: AtomicU64 = AtomicU64::new(0);

struct CloseOnDrop(u64);

impl CloseOnDrop {
    fn begin() -> Self {
        Self(LATEST.fetch_add(1, Ordering::Relaxed) + 1)
    }
}

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        if LATEST.load(Ordering::Relaxed) == self.0 {
            close_auth_session();
        }
    }
}

pub(crate) async fn open(json: String) -> Reply {
    let args: AuthOpenSessionArgs = arguments(AuthOpenSession::NAME, &json)?;
    let request = AuthSessionRequest::new(args.url, args.callback_scheme)
        .ephemeral(args.ephemeral.unwrap_or(false));
    let url = authorize(request).await?;
    Ok(json!({ "url": url }).to_string())
}

pub(crate) async fn authorize(request: AuthSessionRequest) -> Result<String, NativeError> {
    request
        .check()
        .map_err(|error| NativeError::invalid(&error.message))?;
    claim(claimed(&request.callback_scheme))?;
    let _session = CloseOnDrop::begin();
    match open_auth_session(request).await {
        Ok(AuthSessionOutcome::Completed(url)) => Ok(url),
        Ok(AuthSessionOutcome::Cancelled) => Err(NativeError::new(
            "core/cancelled",
            "the sign-in session was closed",
        )),
        Err(error) => Err(failure(&error)),
    }
}

pub(crate) async fn close() -> Reply {
    close_auth_session();
    Ok("{}".to_owned())
}

fn claim(claimed: Option<bool>) -> Result<(), NativeError> {
    match claimed {
        Some(false) => Err(NativeError::new(
            "auth/missing-url-scheme",
            "the app does not claim the callback scheme (nsh.json schemes)",
        )),
        _ => Ok(()),
    }
}

#[cfg(not(any(target_os = "android", target_os = "macos")))]
fn claimed(_scheme: &str) -> Option<bool> {
    None
}

#[cfg(target_os = "android")]
mod android {
    use jni::{
        JavaVM,
        errors::Result,
        objects::{JObject, JValue},
    };

    pub(super) fn claimed(scheme: &str) -> Option<bool> {
        let android = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(android.vm().cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        let context = unsafe { JObject::from_raw(android.context().cast()) };
        let found = env.with_local_frame(16, |env| -> Result<bool> {
            let link = env.new_string(format!("{scheme}://callback"))?;
            let uri = env
                .call_static_method(
                    "android/net/Uri",
                    "parse",
                    "(Ljava/lang/String;)Landroid/net/Uri;",
                    &[JValue::Object(&link)],
                )?
                .l()?;
            let action = env.new_string("android.intent.action.VIEW")?;
            let intent = env.new_object(
                "android/content/Intent",
                "(Ljava/lang/String;Landroid/net/Uri;)V",
                &[JValue::Object(&action), JValue::Object(&uri)],
            )?;
            let package = env
                .call_method(&context, "getPackageName", "()Ljava/lang/String;", &[])?
                .l()?;
            env.call_method(
                &intent,
                "setPackage",
                "(Ljava/lang/String;)Landroid/content/Intent;",
                &[JValue::Object(&package)],
            )?;
            let packages = env
                .call_method(
                    &context,
                    "getPackageManager",
                    "()Landroid/content/pm/PackageManager;",
                    &[],
                )?
                .l()?;
            let handlers = env
                .call_method(
                    &packages,
                    "queryIntentActivities",
                    "(Landroid/content/Intent;I)Ljava/util/List;",
                    &[JValue::Object(&intent), JValue::Int(0)],
                )?
                .l()?;
            Ok(!env.call_method(&handlers, "isEmpty", "()Z", &[])?.z()?)
        });
        if found.is_err() {
            let _ = env.exception_clear();
        }
        found.ok()
    }
}

#[cfg(target_os = "macos")]
mod apple {
    use objc2::{
        class, msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject},
    };
    use objc2_foundation::{NSBundle, NSString};

    pub(super) fn claimed(scheme: &str) -> Option<bool> {
        let bundle = NSBundle::mainBundle();
        let key = NSString::from_str("CFBundleURLTypes");
        let identifier: Option<Retained<NSString>> =
            unsafe { msg_send![&*bundle, bundleIdentifier] };
        identifier?;
        let types: Option<Retained<AnyObject>> =
            unsafe { msg_send![&*bundle, objectForInfoDictionaryKey: &*key] };
        let schemes = NSString::from_str("CFBundleURLSchemes");
        let claims = items(types.as_deref())
            .iter()
            .filter(|entry| is_kind(entry, class!(NSDictionary)))
            .flat_map(|entry| {
                let listed: Option<Retained<AnyObject>> =
                    unsafe { msg_send![&**entry, objectForKey: &*schemes] };
                items(listed.as_deref())
            })
            .filter(|name| is_kind(name, class!(NSString)))
            .any(|name| {
                let name = unsafe { Retained::cast_unchecked::<NSString>(name) };
                name.to_string().eq_ignore_ascii_case(scheme)
            });
        Some(claims)
    }

    fn items(list: Option<&AnyObject>) -> Vec<Retained<AnyObject>> {
        let Some(list) = list.filter(|list| is_kind(list, class!(NSArray))) else {
            return Vec::new();
        };
        let count: usize = unsafe { msg_send![list, count] };
        (0..count)
            .filter_map(|index| -> Option<Retained<AnyObject>> {
                unsafe { msg_send![list, objectAtIndex: index] }
            })
            .collect()
    }

    fn is_kind(object: &AnyObject, class: &AnyClass) -> bool {
        unsafe { msg_send![object, isKindOfClass: class] }
    }
}

fn failure(error: &AuthSessionError) -> NativeError {
    if error.code.as_deref() == Some(UNAVAILABLE) {
        NativeError::new("core/unavailable", "nothing here can show a sign-in page")
    } else {
        NativeError::host("the sign-in page did not open")
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::RefCell,
        sync::{Mutex, MutexGuard},
        time::Duration,
    };

    use nsh_core::prelude::*;
    use nsh_engine::{EngineConfig, Root};
    use nsh_firebase_core::lock;
    use nsh_testing::Headless;

    use super::*;

    const CALL: &str =
        r#"{"url":"https://example.com/authorize?state=secret","callbackScheme":"demo"}"#;

    thread_local! {
        static TASK: RefCell<Option<Spawned<()>>> = const { RefCell::new(None) };
    }

    async fn outcome(limit: Option<Duration>) -> String {
        match crate::bridge::within(limit, open(CALL.to_owned())).await {
            Ok(reply) => {
                let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
                format!("signed in {}", reply["url"].as_str().unwrap())
            }
            Err(error) => error.code,
        }
    }

    #[component]
    fn SigningIn() -> impl IntoElement {
        let result = signal("waiting".to_owned());
        let heard = signal("app heard nothing".to_owned());
        spawn(async move {
            loop {
                let url = next_url_scheme_open().await;
                heard.set(format!("app heard {url}"));
            }
        });
        let sign_in = move |limit: Option<Duration>| {
            let task = spawn(async move {
                let said = outcome(limit).await;
                result.set(said);
            });
            TASK.with_borrow_mut(|slot| *slot = Some(task));
        };
        view()
            .child(text(move || result.get()))
            .child(text(move || heard.get()))
            .child(text("Sign in").on_press(move |_: &()| sign_in(None)))
            .child(text("Briefly").on_press(move |_: &()| {
                sign_in(Some(Duration::from_millis(50)));
            }))
            .child(text("Abort").on_press(|_: &()| {
                if let Some(task) = TASK.take() {
                    task.cancel();
                }
            }))
            .child(text("Close").on_press(|_: &()| {
                spawn(async { close().await });
            }))
    }

    static TURN: Mutex<()> = Mutex::new(());

    fn start() -> (Headless, MutexGuard<'static, ()>) {
        let turn = lock(&TURN);
        let root = Root::of::<SigningIn>().url_schemes(["demo"]);
        let mut app = Headless::start(EngineConfig::new(root)).unwrap();
        app.first_render().unwrap();
        (app, turn)
    }

    #[test]
    fn the_callback_resolves_the_session() {
        let (mut app, _turn) = start();
        app.press("Sign in").unwrap();
        app.wait_for("text:waiting").unwrap();
        app.open_with_url("demo://done?code=8").unwrap();
        app.wait_for("text:signed in demo://done?code=8").unwrap();
    }

    #[test]
    fn a_session_past_its_deadline_gives_its_links_back() {
        let (mut app, _turn) = start();
        app.press("Briefly").unwrap();
        app.wait_for("text:core/timeout").unwrap();
        app.open_with_url("demo://late").unwrap();
        app.wait_for("text:app heard demo://late").unwrap();
    }

    #[test]
    fn an_aborted_session_gives_its_links_back() {
        let (mut app, _turn) = start();
        app.press("Sign in").unwrap();
        app.wait_for("text:waiting").unwrap();
        app.press("Abort").unwrap();
        app.open_with_url("demo://late").unwrap();
        app.wait_for("text:app heard demo://late").unwrap();
    }

    #[test]
    fn a_new_session_cancels_the_old_one_and_keeps_waiting() {
        let (mut app, _turn) = start();
        app.press("Sign in").unwrap();
        app.press("Sign in").unwrap();
        app.wait_for("text:core/cancelled").unwrap();
        app.open_with_url("demo://done?code=9").unwrap();
        app.wait_for("text:signed in demo://done?code=9").unwrap();
    }

    #[test]
    fn closing_the_session_cancels_it() {
        let (mut app, _turn) = start();
        app.press("Sign in").unwrap();
        app.wait_for("text:waiting").unwrap();
        app.press("Close").unwrap();
        app.wait_for("text:core/cancelled").unwrap();
    }

    #[test]
    fn a_failed_browser_is_a_host_error_that_repeats_no_url() {
        let error = failure(&AuthSessionError::failed(
            "https://example.com/?state=secret",
        ));
        assert_eq!(error.code, "core/host-error");
        assert!(!error.message.contains("secret"));
    }

    #[test]
    fn a_scheme_the_app_does_not_claim_is_a_missing_url_scheme() {
        let error = claim(Some(false)).unwrap_err();
        assert_eq!(error.code, "auth/missing-url-scheme");
        assert_eq!(claim(Some(true)), Ok(()));
        assert_eq!(claim(None), Ok(()));
    }

    #[tokio::test]
    async fn a_scheme_the_app_cannot_claim_is_an_invalid_argument() {
        let json = r#"{"url":"https://example.com/a?state=secret","callbackScheme":"https"}"#;
        let error = open(json.to_owned()).await.unwrap_err();
        assert_eq!(error.code, "core/invalid-argument");
        assert!(!error.message.contains("secret"));
    }
}
