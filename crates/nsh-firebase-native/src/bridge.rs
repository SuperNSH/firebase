#![cfg_attr(not(any(nshfb_apple, target_os = "android")), allow(dead_code))]

use std::{
    collections::HashMap,
    fmt,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use futures_util::future::{Either, select};
use nsh_core::prelude::timer;
use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

type Reply = Result<String, NativeError>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeError {
    pub code: String,
    pub message: String,
}

impl NativeError {
    pub(crate) fn new(code: &str, message: &str) -> Self {
        Self {
            code: code.to_owned(),
            message: message.to_owned(),
        }
    }

    pub(crate) fn unavailable() -> Self {
        Self::new(
            "core/unavailable",
            "this build carries no Firebase SDK for this platform",
        )
    }

    fn from_payload(json: &str) -> Self {
        let payload: Value = serde_json::from_str(json).unwrap_or_default();
        let field =
            |name: &str, fallback: &str| payload[name].as_str().unwrap_or(fallback).to_owned();
        Self {
            code: field("code", "core/host-error"),
            message: field("message", "the native call failed"),
        }
    }
}

impl fmt::Display for NativeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for NativeError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeEvent {
    pub name: String,
    pub json: String,
}

#[derive(Default)]
struct State {
    last_id: u64,
    calls: HashMap<u64, oneshot::Sender<Reply>>,
    listeners: HashMap<u64, mpsc::UnboundedSender<NativeEvent>>,
}

impl State {
    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }
}

fn state() -> MutexGuard<'static, State> {
    static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) struct Pending {
    id: u64,
    reply: oneshot::Receiver<Reply>,
}

pub(crate) fn begin() -> Pending {
    let (sender, reply) = oneshot::channel();
    let mut state = state();
    let id = state.next_id();
    state.calls.insert(id, sender);
    Pending { id, reply }
}

impl Pending {
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub(crate) async fn wait(mut self, limit: Duration) -> Reply {
        match select(&mut self.reply, timer(limit)).await {
            Either::Left((Ok(reply), _)) => reply,
            Either::Left((Err(_), _)) => Err(NativeError::new(
                "core/host-error",
                "the native call was dropped",
            )),
            Either::Right(_) => Err(NativeError::new(
                "core/timeout",
                "the native call did not answer",
            )),
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        state().calls.remove(&self.id);
    }
}

pub(crate) fn complete(id: u64, ok: bool, json: String) {
    let Some(sender) = state().calls.remove(&id) else {
        return;
    };
    let reply = if ok {
        Ok(json)
    } else {
        Err(NativeError::from_payload(&json))
    };
    let _ = sender.send(reply);
}

#[derive(Clone)]
pub(crate) struct Subscription(u64);

impl Subscription {
    pub(crate) fn stop(&self) {
        state().listeners.remove(&self.0);
    }

    fn is_active(&self) -> bool {
        state().listeners.contains_key(&self.0)
    }
}

pub struct Events {
    subscription: Subscription,
    receiver: mpsc::UnboundedReceiver<NativeEvent>,
}

pub fn subscribe() -> Events {
    let (sender, receiver) = mpsc::unbounded_channel();
    let mut state = state();
    let id = state.next_id();
    state.listeners.insert(id, sender);
    Events {
        subscription: Subscription(id),
        receiver,
    }
}

impl Events {
    pub async fn next(&mut self) -> Option<NativeEvent> {
        let event = self.receiver.recv().await?;
        self.subscription.is_active().then_some(event)
    }

    pub(crate) fn subscription(&self) -> Subscription {
        self.subscription.clone()
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        self.subscription.stop();
    }
}

pub(crate) fn emit(name: String, json: String) {
    let event = NativeEvent { name, json };
    for listener in state().listeners.values() {
        let _ = listener.send(event.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_millis(50);

    #[tokio::test]
    async fn a_reply_resolves_its_call() {
        let pending = begin();
        complete(pending.id(), true, "{\"id\":1}".into());
        assert_eq!(pending.wait(LIMIT).await, Ok("{\"id\":1}".into()));
    }

    #[tokio::test]
    async fn the_second_reply_is_ignored() {
        let pending = begin();
        complete(pending.id(), true, "first".into());
        complete(pending.id(), true, "second".into());
        assert_eq!(pending.wait(LIMIT).await, Ok("first".into()));
    }

    #[tokio::test]
    async fn a_failure_keeps_its_code() {
        let pending = begin();
        complete(
            pending.id(),
            false,
            r#"{"code":"core/not-configured","message":"no app"}"#.into(),
        );
        assert_eq!(
            pending.wait(LIMIT).await,
            Err(NativeError::new("core/not-configured", "no app"))
        );
    }

    #[tokio::test]
    async fn a_call_without_a_reply_times_out() {
        let error = begin().wait(LIMIT).await.unwrap_err();
        assert_eq!(error.code, "core/timeout");
    }

    #[test]
    fn a_dropped_call_is_forgotten() {
        let pending = begin();
        let id = pending.id();
        drop(pending);
        assert!(!state().calls.contains_key(&id));
    }

    #[tokio::test]
    async fn events_reach_a_listener_until_it_stops() {
        let mut events = subscribe();
        emit("firebase.messaging.message".into(), "{}".into());
        let event = events.next().await.unwrap();
        assert_eq!(event.name, "firebase.messaging.message");
        events.subscription().stop();
        emit("firebase.messaging.message".into(), "{}".into());
        assert_eq!(events.next().await, None);
    }

    #[tokio::test]
    async fn a_stopped_listener_gets_no_queued_event() {
        let mut events = subscribe();
        emit("firebase.messaging.message".into(), "{}".into());
        events.subscription().stop();
        assert_eq!(events.next().await, None);
    }
}
