use std::sync::atomic::{AtomicU64, Ordering};

use nsh_firebase_core::{
    WireCall,
    wire_gen::{AuthOpenSession, AuthOpenSessionArgs},
};
use nsh_oauth2::{
    AuthSessionError, AuthSessionOutcome, AuthSessionRequest, UNAVAILABLE, close_auth_session,
    open_auth_session,
};
use serde_json::json;

use crate::bridge::{NativeError, Reply, arguments};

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
    request
        .check()
        .map_err(|error| NativeError::invalid(&error.message))?;
    let _session = CloseOnDrop::begin();
    match open_auth_session(request).await {
        Ok(AuthSessionOutcome::Completed(url)) => Ok(json!({ "url": url }).to_string()),
        Ok(_) => Err(NativeError::new(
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

    #[tokio::test]
    async fn a_scheme_the_app_cannot_claim_is_an_invalid_argument() {
        let json = r#"{"url":"https://example.com/a?state=secret","callbackScheme":"https"}"#;
        let error = open(json.to_owned()).await.unwrap_err();
        assert_eq!(error.code, "core/invalid-argument");
        assert!(!error.message.contains("secret"));
    }
}
