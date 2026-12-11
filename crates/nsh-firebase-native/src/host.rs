use std::{pin::pin, sync::Arc};

use futures_util::future::{Either, select};
use nsh_core::prelude::{spawn, try_os};
use nsh_firebase_core::{
    Capabilities, FirebaseError, FirebaseHost, HostListener, LogLevel, Subscription,
    host::HostCallFuture, logging::log, set_default_host,
};
use serde_json::Value as JsonValue;
use tokio::sync::oneshot;

use crate::bridge::{NativeError, Reply, bridge};

pub fn install() {
    set_default_host(Some(Arc::new(NativeHost)));
}

struct NativeHost;

impl FirebaseHost for NativeHost {
    fn available(&self) -> bool {
        crate::available()
    }

    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        if try_os().is_none() {
            let error = firebase_error(NativeError::unavailable());
            return Box::pin(std::future::ready(Err(error)));
        }
        let (mut answer, reply) = oneshot::channel();
        let name = name.to_owned();
        let json = arguments(args);
        spawn(async move {
            let reply = {
                let work = pin!(crate::call(&name, &json));
                match select(work, pin!(answer.closed())).await {
                    Either::Left((reply, _)) => Some(reply),
                    Either::Right(_) => None,
                }
            };
            if let Some(reply) = reply {
                let _ = answer.send(decoded(reply));
            }
        });
        Box::pin(async move {
            reply.await.unwrap_or_else(|_| {
                Err(firebase_error(NativeError::host(
                    "the app stopped before the native call answered",
                )))
            })
        })
    }

    fn post(&self, name: &str, args: JsonValue) -> Result<(), FirebaseError> {
        if try_os().is_none() {
            return Err(firebase_error(NativeError::unavailable()));
        }
        let name = name.to_owned();
        let json = arguments(args);
        spawn(async move {
            if let Err(error) = crate::call(&name, &json).await {
                log(
                    LogLevel::Debug,
                    "firebase",
                    &format!("{name} failed: {}", error.code),
                );
            }
        });
        Ok(())
    }

    fn on(&self, event: &str, listener: HostListener) -> Subscription {
        if try_os().is_none() {
            return Subscription::none();
        }
        let mut events = bridge().subscribe(Some(event));
        let subscription = events.subscription();
        spawn(async move {
            while let Some(event) = events.next().await {
                match serde_json::from_str(&event.json) {
                    Ok(payload) => listener(&payload),
                    Err(_) => log(
                        LogLevel::Warn,
                        "firebase",
                        &format!("{} arrived with a payload that is not JSON", event.name),
                    ),
                }
            }
        });
        Subscription::new(move || subscription.stop())
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(crate::current_capabilities())
    }
}

fn arguments(args: JsonValue) -> String {
    match args {
        JsonValue::Null => "{}".to_owned(),
        args => args.to_string(),
    }
}

fn decoded(reply: Reply) -> Result<JsonValue, FirebaseError> {
    let json = reply.map_err(firebase_error)?;
    serde_json::from_str(&json)
        .map_err(|_| firebase_error(NativeError::host("the native call answered no JSON")))
}

fn firebase_error(error: NativeError) -> FirebaseError {
    let mut failure = FirebaseError::new(&error.code, error.message.clone());
    failure.native_code = error.native_code().map(str::to_owned);
    failure
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use nsh_core::prelude::*;
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::Headless;

    use super::*;

    const EVENT: &str = "firebase.installations.idChanged";

    thread_local! {
        static HEARING: RefCell<Option<nsh_firebase_core::Subscription>> =
            const { RefCell::new(None) };
    }

    #[component]
    fn HostApp() -> impl IntoElement {
        let line = signal("idle".to_owned());
        view()
            .child(text(move || line.get()))
            .child(text("Call").on_press(move |_: &()| {
                let call = NativeHost.call("firebase.messaging.token", JsonValue::Null);
                spawn(async move {
                    line.set(
                        call.await
                            .map_or_else(|error| error.code, |_| "a value".to_owned()),
                    );
                });
            }))
            .child(text("Listen").on_press(move |_: &()| {
                let heard = NativeHost.on(
                    EVENT,
                    Rc::new(move |payload| {
                        line.set(payload["id"].as_str().unwrap_or_default().to_owned());
                    }),
                );
                HEARING.set(Some(heard));
            }))
            .child(text("Stop").on_press(move |_: &()| {
                HEARING.set(None);
                line.set("stopped".to_owned());
            }))
    }

    fn start() -> Headless {
        let mut app = Headless::start(EngineConfig::new(Root::of::<HostApp>())).unwrap();
        app.first_render().unwrap();
        app
    }

    #[test]
    fn a_native_call_without_an_sdk_is_unavailable() {
        let mut app = start();
        app.press("Call").unwrap();
        app.wait_for("text:core/unavailable").unwrap();
    }

    #[test]
    fn an_event_reaches_its_listener_until_it_stops() {
        let mut app = start();
        bridge().emit(EVENT.into(), r#"{"id":"early"}"#.into());
        app.press("Listen").unwrap();
        app.wait_for("text:early").unwrap();
        bridge().emit(EVENT.into(), "not json".into());
        bridge().emit(EVENT.into(), r#"{"id":"live"}"#.into());
        app.wait_for("text:live").unwrap();
        app.press("Stop").unwrap();
        bridge().emit(EVENT.into(), r#"{"id":"late"}"#.into());
        app.wait_for("text:stopped").unwrap();
    }

    #[tokio::test]
    async fn without_an_engine_a_call_fails_and_never_panics() {
        let error = NativeHost
            .call("firebase.auth.openSession", JsonValue::Null)
            .await
            .unwrap_err();
        assert_eq!(error.code, "core/unavailable");
        assert!(
            NativeHost
                .post("firebase.crashlytics.log", JsonValue::Null)
                .is_err()
        );
        drop(NativeHost.on(EVENT, Rc::new(|_| {})));
    }

    #[test]
    fn a_failure_keeps_the_sdks_own_code() {
        let mut error = NativeError::new("messaging/token-failed", "no token");
        error.details = Some(serde_json::json!({ "nativeCode": "SERVICE_NOT_AVAILABLE" }));
        let error = firebase_error(error);
        assert_eq!(error.code, "messaging/token-failed");
        assert_eq!(error.native_code.as_deref(), Some("SERVICE_NOT_AVAILABLE"));
    }
}
