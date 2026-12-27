#![cfg_attr(not(any(nshfb_apple, target_os = "android")), allow(dead_code))]

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fmt,
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::pin,
    sync::{Arc, LazyLock, Mutex, MutexGuard},
    time::Duration,
};

use futures_util::future::{Either, select};
use nsh_core::prelude::timer;
use nsh_firebase_core::{
    WireCall, lock,
    wire_gen::{AuthVerifyPhone, CALLS, EVENT_QUEUE_LIMIT},
};
use serde::de::DeserializeOwned;
use serde_json::{Value as JsonValue, json};
use tokio::sync::{mpsc, oneshot};

const DEFAULT_TIMEOUT_MS: u64 = 30_000;

pub(crate) type Reply = Result<String, NativeError>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeError {
    pub code: String,
    pub message: String,
    pub details: Option<JsonValue>,
}

impl NativeError {
    pub(crate) fn new(code: &str, message: &str) -> Self {
        Self {
            code: code.to_owned(),
            message: message.to_owned(),
            details: None,
        }
    }

    pub(crate) fn unavailable() -> Self {
        Self::new(
            "core/unavailable",
            "this build carries no Firebase SDK for this platform",
        )
    }

    pub(crate) fn host(message: &str) -> Self {
        Self::new("core/host-error", message)
    }

    pub(crate) fn invalid(message: &str) -> Self {
        Self::new("core/invalid-argument", message)
    }

    fn from_payload(json: &str) -> Self {
        let payload: JsonValue = serde_json::from_str(json).unwrap_or_default();
        let field =
            |name: &str, fallback: &str| payload[name].as_str().unwrap_or(fallback).to_owned();
        Self {
            code: field("code", "core/host-error"),
            message: field("message", "the native call failed"),
            details: payload
                .get("details")
                .filter(|details| !details.is_null())
                .cloned(),
        }
    }

    pub(crate) fn native_code(&self) -> Option<&str> {
        self.details.as_ref()?["nativeCode"].as_str()
    }

    pub(crate) fn to_payload(&self) -> String {
        let mut payload = json!({ "code": self.code, "message": self.message });
        if let Some(details) = &self.details {
            payload["details"] = details.clone();
        }
        payload.to_string()
    }
}

impl fmt::Display for NativeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for NativeError {}

#[derive(Clone, PartialEq, Eq)]
pub struct NativeEvent {
    pub name: String,
    pub json: String,
}

impl fmt::Debug for NativeEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NativeEvent({}, {} bytes)", self.name, self.json.len())
    }
}

struct Listener {
    event: Option<String>,
    sender: mpsc::UnboundedSender<NativeEvent>,
}

impl Listener {
    fn hears(&self, event: &NativeEvent) -> bool {
        self.event.as_ref().is_none_or(|name| *name == event.name)
    }
}

#[derive(Default)]
struct State {
    last_id: u64,
    calls: HashMap<u64, oneshot::Sender<Reply>>,
    listeners: BTreeMap<u64, Listener>,
    unheard: VecDeque<NativeEvent>,
}

impl State {
    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }
}

#[derive(Clone, Default)]
pub(crate) struct Bridge(Arc<Mutex<State>>);

pub(crate) fn bridge() -> &'static Bridge {
    static BRIDGE: LazyLock<Bridge> = LazyLock::new(Bridge::default);
    &BRIDGE
}

impl Bridge {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.0)
    }

    pub(crate) fn begin(&self) -> Pending {
        let (sender, reply) = oneshot::channel();
        let mut state = self.state();
        let id = state.next_id();
        state.calls.insert(id, sender);
        Pending {
            bridge: self.clone(),
            id,
            reply,
        }
    }

    pub(crate) fn complete(&self, id: u64, ok: bool, json: String) {
        if ok {
            self.answer(id, Ok(json));
        } else {
            self.answer(id, Err(NativeError::from_payload(&json)));
        }
    }

    pub(crate) fn fail(&self, id: u64, error: NativeError) {
        self.answer(id, Err(error));
    }

    fn answer(&self, id: u64, reply: Reply) {
        let sender = self.state().calls.remove(&id);
        if let Some(sender) = sender {
            let _ = sender.send(reply);
        }
    }

    pub(crate) fn emit(&self, name: String, json: String) {
        let event = NativeEvent { name, json };
        let mut state = self.state();
        let mut heard = false;
        for listener in state.listeners.values().filter(|one| one.hears(&event)) {
            heard |= listener.sender.send(event.clone()).is_ok();
        }
        if heard {
            return;
        }
        state.unheard.push_back(event);
        if state.unheard.len() > EVENT_QUEUE_LIMIT {
            state.unheard.pop_front();
        }
    }

    pub(crate) fn subscribe(&self, event: Option<&str>) -> Events {
        let (sender, receiver) = mpsc::unbounded_channel();
        let listener = Listener {
            event: event.map(str::to_owned),
            sender,
        };
        let mut state = self.state();
        for event in std::mem::take(&mut state.unheard) {
            if !listener.hears(&event) {
                state.unheard.push_back(event);
            } else if listener.sender.send(event).is_err() {
                break;
            }
        }
        let id = state.next_id();
        state.listeners.insert(id, listener);
        Events {
            subscription: Subscription {
                bridge: self.clone(),
                id,
            },
            receiver,
        }
    }
}

pub(crate) struct Pending {
    bridge: Bridge,
    id: u64,
    reply: oneshot::Receiver<Reply>,
}

impl Pending {
    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub(crate) async fn wait(mut self) -> Reply {
        (&mut self.reply)
            .await
            .unwrap_or_else(|_| Err(NativeError::host("the native call was dropped")))
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.bridge.state().calls.remove(&self.id);
    }
}

#[derive(Clone)]
pub(crate) struct Subscription {
    bridge: Bridge,
    id: u64,
}

impl Subscription {
    pub(crate) fn stop(&self) {
        self.bridge.state().listeners.remove(&self.id);
    }

    fn is_active(&self) -> bool {
        self.bridge.state().listeners.contains_key(&self.id)
    }
}

pub struct Events {
    subscription: Subscription,
    receiver: mpsc::UnboundedReceiver<NativeEvent>,
}

pub fn subscribe() -> Events {
    bridge().subscribe(None)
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

pub(crate) fn deadline(name: &str, json: &str) -> Option<Duration> {
    let listed = CALLS
        .iter()
        .find(|(call, _)| *call == name)
        .map_or(DEFAULT_TIMEOUT_MS, |(_, ms)| *ms);
    let asked = (name == AuthVerifyPhone::NAME)
        .then(|| serde_json::from_str::<JsonValue>(json).ok())
        .flatten()
        .and_then(|args| args["timeoutMs"].as_u64())
        .filter(|ms| *ms > 0);
    match asked.map_or(listed, |ms| ms.max(listed)) {
        0 => None,
        ms => Some(Duration::from_millis(ms)),
    }
}

pub(crate) async fn within(limit: Option<Duration>, work: impl Future<Output = Reply>) -> Reply {
    let Some(limit) = limit else {
        return work.await;
    };
    match select(pin!(work), timer(limit)).await {
        Either::Left((reply, _)) => reply,
        Either::Right(_) => Err(NativeError::new(
            "core/timeout",
            "the native call did not answer in time",
        )),
    }
}

pub(crate) fn contained(callback: impl FnOnce()) {
    let _ = catch_unwind(AssertUnwindSafe(callback));
}

#[cfg_attr(not(any(nshfb_session, nshfb_secure)), allow(dead_code))]
pub(crate) fn arguments<T: DeserializeOwned>(name: &str, json: &str) -> Result<T, NativeError> {
    serde_json::from_str(json)
        .map_err(|_| NativeError::invalid(&format!("the arguments of {name} have another shape")))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    const LIMIT: Option<Duration> = Some(Duration::from_millis(50));

    async fn wait(pending: Pending) -> Reply {
        within(LIMIT, pending.wait()).await
    }

    #[tokio::test]
    async fn a_reply_resolves_its_call() {
        let bridge = Bridge::default();
        let pending = bridge.begin();
        bridge.complete(pending.id(), true, "{\"id\":1}".into());
        assert_eq!(wait(pending).await, Ok("{\"id\":1}".into()));
    }

    #[tokio::test]
    async fn the_second_reply_is_ignored() {
        let bridge = Bridge::default();
        let pending = bridge.begin();
        bridge.complete(pending.id(), true, "first".into());
        bridge.complete(pending.id(), false, "second".into());
        assert_eq!(wait(pending).await, Ok("first".into()));
    }

    #[tokio::test]
    async fn a_dropped_reply_is_a_host_error() {
        let bridge = Bridge::default();
        let pending = bridge.begin();
        drop(bridge.state().calls.remove(&pending.id()));
        assert_eq!(wait(pending).await.unwrap_err().code, "core/host-error");
    }

    #[tokio::test]
    async fn a_failure_keeps_its_code_and_details() {
        let bridge = Bridge::default();
        let pending = bridge.begin();
        bridge.complete(
            pending.id(),
            false,
            r#"{"code":"messaging/token-failed","message":"no token","details":{"nativeCode":"X"}}"#
                .into(),
        );
        let error = wait(pending).await.unwrap_err();
        assert_eq!(error.code, "messaging/token-failed");
        assert_eq!(error.message, "no token");
        assert_eq!(error.native_code(), Some("X"));
    }

    #[tokio::test]
    async fn a_failure_that_is_not_json_is_a_host_error() {
        let bridge = Bridge::default();
        let pending = bridge.begin();
        bridge.complete(pending.id(), false, "boom".into());
        assert_eq!(wait(pending).await.unwrap_err().code, "core/host-error");
    }

    #[tokio::test]
    async fn a_call_without_a_reply_times_out_and_is_forgotten() {
        let bridge = Bridge::default();
        let error = wait(bridge.begin()).await.unwrap_err();
        assert_eq!(error.code, "core/timeout");
        assert!(bridge.state().calls.is_empty());
    }

    #[tokio::test]
    async fn a_reply_from_another_thread_arrives() {
        let bridge = Bridge::default();
        let pending = bridge.begin();
        let (other, id) = (bridge.clone(), pending.id());
        std::thread::Builder::new()
            .spawn(move || other.complete(id, true, "{}".into()))
            .unwrap();
        assert_eq!(wait(pending).await, Ok("{}".into()));
    }

    #[test]
    fn a_dropped_call_is_forgotten() {
        let bridge = Bridge::default();
        drop(bridge.begin());
        assert!(bridge.state().calls.is_empty());
    }

    #[test]
    fn every_call_waits_as_long_as_the_contract_says() {
        let ms = |name, json| deadline(name, json).map(|limit| limit.as_millis());
        assert_eq!(ms("firebase.messaging.token", "{}"), Some(30_000));
        assert_eq!(ms("firebase.remote-config.fetch", "{}"), Some(70_000));
        assert_eq!(ms("firebase.auth.openSession", "{}"), Some(300_000));
        assert_eq!(ms("firebase.messaging.requestPermission", "{}"), None);
        assert_eq!(ms("firebase.unknown.call", "{}"), Some(30_000));
    }

    #[test]
    fn phone_verification_waits_as_long_as_the_app_asks() {
        let ms = |json| deadline(AuthVerifyPhone::NAME, json).map(|limit| limit.as_millis());
        assert_eq!(ms(r#"{"timeoutMs":60000}"#), Some(120_000));
        assert_eq!(ms(r#"{"timeoutMs":180000}"#), Some(180_000));
        assert_eq!(ms(r#"{"timeoutMs":0}"#), Some(120_000));
        assert_eq!(ms("{}"), Some(120_000));
    }

    extern "C" fn panicking_callback() {
        contained(|| panic!("inside a native callback"));
    }

    #[test]
    fn a_panic_in_a_callback_stays_inside() {
        panicking_callback();
    }

    #[tokio::test]
    async fn events_reach_a_listener_until_it_stops() {
        let bridge = Bridge::default();
        let mut events = bridge.subscribe(None);
        bridge.emit("firebase.messaging.message".into(), "{}".into());
        assert_eq!(
            events.next().await.unwrap().name,
            "firebase.messaging.message"
        );
        events.subscription().stop();
        bridge.emit("firebase.messaging.message".into(), "{}".into());
        assert_eq!(events.next().await, None);
    }

    #[tokio::test]
    async fn a_stopped_listener_gets_no_queued_event() {
        let bridge = Bridge::default();
        let mut events = bridge.subscribe(None);
        bridge.emit("firebase.messaging.message".into(), "{}".into());
        events.subscription().stop();
        assert_eq!(events.next().await, None);
    }

    #[tokio::test]
    async fn early_events_wait_for_their_listener_and_replay_once() {
        let bridge = Bridge::default();
        bridge.emit("a".into(), "1".into());
        bridge.emit("b".into(), "2".into());
        let mut b = bridge.subscribe(Some("b"));
        assert_eq!(b.next().await.unwrap().json, "2");
        let mut all = bridge.subscribe(None);
        bridge.emit("c".into(), "3".into());
        assert_eq!(all.next().await.unwrap().json, "1");
        assert_eq!(all.next().await.unwrap().json, "3");
        assert!(bridge.state().unheard.is_empty());
    }

    #[test]
    fn only_the_newest_hundred_early_events_wait() {
        let bridge = Bridge::default();
        for n in 0..105 {
            bridge.emit("a".into(), n.to_string());
        }
        let mut events = bridge.subscribe(None);
        assert_eq!(events.receiver.try_recv().unwrap().json, "5");
        assert_eq!(events.receiver.len(), 99);
    }

    #[test]
    fn debug_output_never_holds_a_payload() {
        let event = NativeEvent {
            name: "firebase.messaging.message".into(),
            json: "secret".into(),
        };
        assert!(!format!("{event:?}").contains("secret"));
    }
}
