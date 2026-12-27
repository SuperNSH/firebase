use std::collections::VecDeque;
use std::future::poll_fn;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use nsh_core::element::{EngineId, engine_id};
use nsh_core::platform::HttpRequest;
use nsh_core::prelude::{Owner, set_timeout, spawn};
use nsh_firebase_core::error::{ACCESS_DENIED, FirebaseError};
use serde_json::Value as JsonValue;

use crate::sse::{FrameParser, SseEvent, apply_event};

const QUIET_CHECK_MS: u64 = 25_000;
const QUIET_CHECKS: u32 = 3;
const MAX_RETRY_AFTER: Duration = Duration::from_secs(3_600);
const REVOKING_STATUSES: [u16; 4] = [400, 401, 403, 404];

type RequestFactory = Arc<dyn Fn() -> HttpRequest + Send + Sync>;

pub type Listener = Arc<dyn Fn(Option<&JsonValue>, ListenStatus) + Send + Sync>;

pub trait StreamSink: Send + Sync {
    fn retry_after(&self, _wait: Duration) {}
    fn head(&self, status: u16);
    fn data(&self, chunk: Vec<u8>);
    fn end(&self);
    fn failed(&self, message: String);
}

pub trait StreamTask: Send {
    fn cancel(self: Box<Self>);
}

pub trait StreamTransport: Send + Sync {
    fn open(&self, request: HttpRequest, sink: Arc<dyn StreamSink>) -> Box<dyn StreamTask>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListenStatus {
    Connecting,
    Live,
    Reconnecting { attempt: u32 },
    Revoked,
}

impl ListenStatus {
    pub fn label(&self) -> &'static str {
        match self {
            ListenStatus::Connecting => "connecting",
            ListenStatus::Live => "live",
            ListenStatus::Reconnecting { .. } => "reconnecting",
            ListenStatus::Revoked => "revoked",
        }
    }
}

pub trait ReconnectClock: Send + Sync {
    fn after(&self, delay_ms: u64, fire: Box<dyn FnOnce() + Send>);

    fn schedule(&self, delay_ms: u64, fire: Box<dyn FnOnce() + Send>) -> bool {
        self.after(delay_ms, fire);
        true
    }
}

pub struct EngineReconnect;

impl ReconnectClock for EngineReconnect {
    fn after(&self, delay_ms: u64, fire: Box<dyn FnOnce() + Send>) {
        // why: NSH cancels a timer with its component, and a listener lives until it is turned off.
        Owner::detached().run(|| set_timeout(Duration::from_millis(delay_ms), fire));
    }
}

pub struct ThreadReconnect;

impl ReconnectClock for ThreadReconnect {
    fn after(&self, delay_ms: u64, fire: Box<dyn FnOnce() + Send>) {
        self.schedule(delay_ms, fire);
    }

    fn schedule(&self, delay_ms: u64, fire: Box<dyn FnOnce() + Send>) -> bool {
        if cfg!(target_arch = "wasm32") || engine_id().is_some() {
            EngineReconnect.after(delay_ms, fire);
            return true;
        }
        std::thread::Builder::new()
            .name("nsh-firebase-reconnect".to_owned())
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(delay_ms));
                fire();
            })
            .is_ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconnectPolicy {
    pub base_ms: u64,
    pub cap_ms: u64,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            base_ms: 1_000,
            cap_ms: 30_000,
        }
    }
}

impl ReconnectPolicy {
    pub fn new(base_ms: u64, cap_ms: u64) -> Self {
        Self { base_ms, cap_ms }
    }

    pub fn delay_ms(&self, attempt: u32) -> u64 {
        self.base_ms
            .saturating_mul(1_u64 << attempt.saturating_sub(1).min(31))
            .min(self.cap_ms)
    }
}

#[derive(Clone)]
pub struct ListenHandle {
    stop: Arc<dyn Fn() + Send + Sync>,
}

impl ListenHandle {
    pub(crate) fn new(stop: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            stop: Arc::new(stop),
        }
    }

    pub fn off(&self) {
        (self.stop)();
    }
}

pub struct ListenSignals {
    pub value: nsh_core::prelude::Signal<Option<JsonValue>>,
    pub status: nsh_core::prelude::Signal<ListenStatus>,
    pub handle: ListenHandle,
}

impl ListenSignals {
    pub fn off(&self) {
        self.handle.off();
    }
}

struct Listening {
    request: RequestFactory,
    transport: Arc<dyn StreamTransport>,
    clock: Arc<dyn ReconnectClock>,
    policy: ReconnectPolicy,
    listener: Listener,
    engine: Option<EngineId>,
    inbox: Mutex<Inbox>,
    closed: AtomicBool,
    attempts: AtomicU32,
    cache: Mutex<Option<JsonValue>>,
    status: Mutex<ListenStatus>,
    task: Mutex<Option<Box<dyn StreamTask>>>,
}

#[derive(Default)]
struct Inbox {
    steps: VecDeque<Step>,
    waker: Option<Waker>,
}

enum Step {
    Connect,
    Quiet(Arc<Connection>),
    Stream(Arc<Connection>, StreamEvent),
}

enum StreamEvent {
    RetryAfter(Duration),
    Head(u16),
    Data(Vec<u8>),
    Refused,
    Lost,
}

#[derive(Default)]
struct Connection {
    over: AtomicBool,
    quiet_checks: AtomicU32,
    retry_after: Mutex<Duration>,
    parser: Mutex<FrameParser>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Listening {
    fn submit(self: &Arc<Self>, step: Step) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        if self.engine.is_some() {
            let mut inbox = lock(&self.inbox);
            if engine_id() != self.engine || !inbox.steps.is_empty() {
                inbox.steps.push_back(step);
                let waker = inbox.waker.take();
                drop(inbox);
                if let Some(waker) = waker {
                    waker.wake();
                }
                return;
            }
        }
        self.perform(step);
    }

    fn drain(self: &Arc<Self>, cx: &mut Context<'_>) -> Poll<()> {
        loop {
            if self.closed.load(Ordering::SeqCst) {
                return Poll::Ready(());
            }
            let step = {
                let mut inbox = lock(&self.inbox);
                let step = inbox.steps.pop_front();
                if step.is_none() {
                    inbox.waker = Some(cx.waker().clone());
                }
                step
            };
            match step {
                Some(step) => self.perform(step),
                None => return Poll::Pending,
            }
        }
    }

    fn perform(self: &Arc<Self>, step: Step) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        match step {
            Step::Connect => self.connect(),
            Step::Quiet(connection) => self.check_quiet(connection),
            Step::Stream(connection, event) => {
                if connection.over.load(Ordering::SeqCst) {
                    return;
                }
                match event {
                    StreamEvent::RetryAfter(wait) => {
                        *lock(&connection.retry_after) = wait.min(MAX_RETRY_AFTER);
                    }
                    StreamEvent::Head(status) => self.head(&connection, status),
                    StreamEvent::Data(chunk) => self.data(&connection, &chunk),
                    StreamEvent::Refused => {
                        self.revoke(&connection);
                        self.report();
                    }
                    StreamEvent::Lost => self.lost(&connection),
                }
            }
        }
    }

    fn connect(self: &Arc<Self>) {
        self.report();
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let connection = Arc::new(Connection::default());
        self.watch(&connection);
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let sink: Arc<dyn StreamSink> = Arc::new(Sink {
            listening: Arc::clone(self),
            connection: Arc::clone(&connection),
        });
        let task = self.transport.open((self.request)(), sink);
        if connection.over.load(Ordering::SeqCst) {
            task.cancel();
            return;
        }
        *lock(&self.task) = Some(task);
        if self.closed.load(Ordering::SeqCst) {
            self.cancel_task();
        }
    }

    fn watch(self: &Arc<Self>, connection: &Arc<Connection>) {
        let step = Step::Quiet(Arc::clone(connection));
        self.wait(connection, QUIET_CHECK_MS, step);
    }

    fn wait(self: &Arc<Self>, connection: &Connection, delay_ms: u64, step: Step) {
        let listening = Arc::clone(self);
        let fire = Box::new(move || listening.submit(step));
        if !self.clock.schedule(delay_ms, fire) {
            self.revoke(connection);
            self.report();
        }
    }

    fn check_quiet(self: &Arc<Self>, connection: Arc<Connection>) {
        if connection.over.load(Ordering::SeqCst) {
            return;
        }
        if connection.quiet_checks.fetch_add(1, Ordering::SeqCst) + 1 < QUIET_CHECKS {
            self.watch(&connection);
            return;
        }
        self.cancel_task();
        self.lost(&connection);
    }

    fn head(self: &Arc<Self>, connection: &Connection, status: u16) {
        connection.quiet_checks.store(0, Ordering::SeqCst);
        if (200..300).contains(&status) {
            self.attempts.store(0, Ordering::SeqCst);
            *lock(&self.status) = ListenStatus::Live;
        } else if REVOKING_STATUSES.contains(&status) {
            self.revoke(connection);
        } else {
            self.cancel_task();
            self.lost(connection);
            return;
        }
        self.report();
    }

    fn data(&self, connection: &Connection, chunk: &[u8]) {
        connection.quiet_checks.store(0, Ordering::SeqCst);
        let events = lock(&connection.parser).feed(chunk);
        if events.is_empty() {
            return;
        }
        let mut revoked = false;
        {
            let mut cache = lock(&self.cache);
            for event in &events {
                match event {
                    SseEvent::Put { .. } | SseEvent::Patch { .. } => apply_event(&mut cache, event),
                    SseEvent::KeepAlive => {}
                    SseEvent::Cancel | SseEvent::AuthRevoked => revoked = true,
                }
            }
        }
        if revoked {
            self.revoke(connection);
        }
        self.report();
    }

    fn lost(self: &Arc<Self>, connection: &Connection) {
        if connection.over.swap(true, Ordering::SeqCst) {
            return;
        }
        let attempt = self.attempts.fetch_add(1, Ordering::SeqCst) + 1;
        *lock(&self.status) = ListenStatus::Reconnecting { attempt };
        self.report();
        let asked_ms = lock(&connection.retry_after).as_millis() as u64;
        let delay_ms = self.policy.delay_ms(attempt).max(asked_ms);
        self.wait(connection, delay_ms, Step::Connect);
    }

    fn revoke(&self, connection: &Connection) {
        connection.over.store(true, Ordering::SeqCst);
        *lock(&self.status) = ListenStatus::Revoked;
        self.close();
    }

    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.cancel_task();
        let waker = lock(&self.inbox).waker.take();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn cancel_task(&self) {
        let task = lock(&self.task).take();
        if let Some(task) = task {
            task.cancel();
        }
    }

    fn report(&self) {
        let value = lock(&self.cache).clone();
        let status = *lock(&self.status);
        // why: the panic hook has already printed the caller's panic, and the stream must outlive it.
        let _ = catch_unwind(AssertUnwindSafe(|| (self.listener)(value.as_ref(), status)));
    }
}

pub fn start_listen(
    request: impl Fn() -> HttpRequest + Send + Sync + 'static,
    transport: Arc<dyn StreamTransport>,
    clock: Arc<dyn ReconnectClock>,
    policy: ReconnectPolicy,
    listener: Listener,
) -> ListenHandle {
    let listening = Arc::new(Listening {
        request: Arc::new(request),
        transport,
        clock,
        policy,
        listener,
        engine: engine_id(),
        inbox: Mutex::default(),
        closed: AtomicBool::new(false),
        attempts: AtomicU32::new(0),
        cache: Mutex::new(None),
        status: Mutex::new(ListenStatus::Connecting),
        task: Mutex::new(None),
    });
    if listening.engine.is_some() {
        let pump = Arc::clone(&listening);
        // why: NSH cancels a task with its component, and a listener lives until it is turned off.
        Owner::detached().run(|| spawn(poll_fn(move |cx| pump.drain(cx))));
    }
    listening.submit(Step::Connect);
    ListenHandle::new(move || listening.close())
}

struct Sink {
    listening: Arc<Listening>,
    connection: Arc<Connection>,
}

impl Sink {
    fn submit(&self, event: StreamEvent) {
        self.listening
            .submit(Step::Stream(Arc::clone(&self.connection), event));
    }
}

impl StreamSink for Sink {
    fn retry_after(&self, wait: Duration) {
        self.submit(StreamEvent::RetryAfter(wait));
    }

    fn head(&self, status: u16) {
        self.submit(StreamEvent::Head(status));
    }

    fn data(&self, chunk: Vec<u8>) {
        self.submit(StreamEvent::Data(chunk));
    }

    fn end(&self) {
        self.submit(StreamEvent::Lost);
    }

    fn failed(&self, message: String) {
        let refused = FirebaseError::from_transport_message(&message).code == ACCESS_DENIED;
        self.submit(if refused {
            StreamEvent::Refused
        } else {
            StreamEvent::Lost
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_wait_doubles_to_the_cap() {
        let policy = ReconnectPolicy::default();
        let waits: Vec<u64> = (1..=6).map(|attempt| policy.delay_ms(attempt)).collect();
        assert_eq!(waits, [1_000, 2_000, 4_000, 8_000, 16_000, 30_000]);
        assert_eq!(policy.delay_ms(20), 30_000);
        let custom = ReconnectPolicy::new(40, 100);
        assert_eq!(custom.delay_ms(1), 40);
        assert_eq!(custom.delay_ms(2), 80);
        assert_eq!(custom.delay_ms(3), 100);
    }

    #[test]
    fn statuses_label_as_the_typescript_side_reports_them() {
        assert_eq!(ListenStatus::Connecting.label(), "connecting");
        assert_eq!(ListenStatus::Live.label(), "live");
        assert_eq!(
            ListenStatus::Reconnecting { attempt: 2 }.label(),
            "reconnecting"
        );
        assert_eq!(ListenStatus::Revoked.label(), "revoked");
    }

    struct Hold(Mutex<Vec<Box<dyn FnOnce() + Send>>>);

    impl Hold {
        fn new() -> Arc<Self> {
            Arc::new(Self(Mutex::new(Vec::new())))
        }

        fn release_all(&self) {
            let held = std::mem::take(&mut *self.0.lock().unwrap());
            for fire in held {
                fire();
            }
        }
    }

    impl ReconnectClock for Hold {
        fn after(&self, _delay_ms: u64, fire: Box<dyn FnOnce() + Send>) {
            self.0.lock().unwrap().push(fire);
        }
    }

    struct Scripted {
        scripts: Mutex<Vec<Vec<u8>>>,
        opens: Mutex<Vec<String>>,
    }

    impl Scripted {
        fn with_scripts(scripts: Vec<Vec<u8>>) -> Arc<Self> {
            Arc::new(Self {
                scripts: Mutex::new(scripts),
                opens: Mutex::new(Vec::new()),
            })
        }

        fn opens(&self) -> Vec<String> {
            self.opens.lock().unwrap().clone()
        }
    }

    impl StreamTransport for Scripted {
        fn open(&self, request: HttpRequest, sink: Arc<dyn StreamSink>) -> Box<dyn StreamTask> {
            self.opens.lock().unwrap().push(request.url);
            let script = {
                let mut scripts = self.scripts.lock().unwrap();
                if scripts.is_empty() {
                    Vec::new()
                } else {
                    scripts.remove(0)
                }
            };
            sink.head(200);
            if !script.is_empty() {
                sink.data(script);
                sink.end();
            }
            Box::new(NoTask)
        }
    }

    struct NoTask;

    impl StreamTask for NoTask {
        fn cancel(self: Box<Self>) {}
    }

    type SeenEntry = (Option<JsonValue>, ListenStatus);

    #[derive(Default, Clone)]
    struct Seen {
        entries: Arc<Mutex<Vec<SeenEntry>>>,
    }

    impl Seen {
        fn listener(self) -> Listener {
            Arc::new(move |value, status| {
                self.entries.lock().unwrap().push((value.cloned(), status));
            })
        }

        fn entries(&self) -> Vec<SeenEntry> {
            self.entries.lock().unwrap().clone()
        }
    }

    fn frames(frames: &[&str]) -> Vec<u8> {
        frames.concat().into_bytes()
    }

    #[test]
    fn a_listener_receives_then_reconnects_and_resyncs_from_the_put() {
        let transport = Scripted::with_scripts(vec![
            frames(&["event: put\ndata: {\"path\":\"/\",\"data\":{\"a\":1}}\n\n"]),
            frames(&[]),
        ]);
        let clock = Hold::new();
        let seen = Seen::default();
        let handle = start_listen(
            || HttpRequest::get("http://127.0.0.1:19000/live.json"),
            transport.clone(),
            clock.clone(),
            ReconnectPolicy::default(),
            seen.clone().listener(),
        );
        let entries = seen.entries();
        assert_eq!(
            entries,
            vec![
                (None, ListenStatus::Connecting),
                (None, ListenStatus::Live),
                (Some(json!({"a": 1})), ListenStatus::Live),
                (
                    Some(json!({"a": 1})),
                    ListenStatus::Reconnecting { attempt: 1 }
                ),
            ],
            "{entries:?}"
        );
        assert_eq!(transport.opens().len(), 1);
        clock.release_all();
        let entries = seen.entries();
        let last = entries.last().expect("reported after the reconnect");
        assert_eq!(*last, (Some(json!({"a": 1})), ListenStatus::Live));
        assert_eq!(transport.opens().len(), 2);
        handle.off();
    }

    #[test]
    fn off_before_the_wait_stops_the_reconnect() {
        let transport = Scripted::with_scripts(vec![frames(&[
            "event: put\ndata: {\"path\":\"/\",\"data\":true}\n\n",
        ])]);
        let clock = Hold::new();
        let seen = Seen::default();
        let handle = start_listen(
            || HttpRequest::get("http://127.0.0.1:19000/live.json"),
            transport.clone(),
            clock.clone(),
            ReconnectPolicy::default(),
            seen.clone().listener(),
        );
        let before = seen.entries().len();
        handle.off();
        clock.release_all();
        assert_eq!(transport.opens().len(), 1);
        assert_eq!(seen.entries().len(), before);
    }

    #[test]
    fn a_cancel_stops_the_listener_without_reconnecting() {
        let transport = Scripted::with_scripts(vec![frames(&["event: cancel\ndata: null\n\n"])]);
        let clock = Hold::new();
        let seen = Seen::default();
        let handle = start_listen(
            || HttpRequest::get("http://127.0.0.1:19000/live.json"),
            transport.clone(),
            clock.clone(),
            ReconnectPolicy::default(),
            seen.clone().listener(),
        );
        let entries = seen.entries();
        assert_eq!(
            entries.last().map(|(_, status)| *status),
            Some(ListenStatus::Revoked),
            "{entries:?}"
        );
        clock.release_all();
        assert_eq!(transport.opens().len(), 1, "no reconnect after a cancel");
        handle.off();
    }

    #[test]
    fn a_failure_status_revokes_instead_of_reconnecting() {
        struct Forbidden;
        impl StreamTransport for Forbidden {
            fn open(
                &self,
                _request: HttpRequest,
                sink: Arc<dyn StreamSink>,
            ) -> Box<dyn StreamTask> {
                sink.head(403);
                sink.end();
                Box::new(NoTask)
            }
        }
        let clock = Hold::new();
        let seen = Seen::default();
        let handle = start_listen(
            || HttpRequest::get("http://127.0.0.1:19000/live.json"),
            Arc::new(Forbidden),
            clock.clone(),
            ReconnectPolicy::default(),
            seen.clone().listener(),
        );
        let entries = seen.entries();
        assert_eq!(
            entries.last().map(|(_, status)| *status),
            Some(ListenStatus::Revoked),
            "{entries:?}"
        );
        clock.release_all();
        handle.off();
    }

    #[test]
    fn a_revoked_stream_is_cancelled_without_the_caller_going_off() {
        struct LateForbidden {
            sink: Mutex<Option<Arc<dyn StreamSink>>>,
            cancelled: Arc<std::sync::atomic::AtomicBool>,
        }
        struct LateTask(Arc<std::sync::atomic::AtomicBool>);
        impl StreamTask for LateTask {
            fn cancel(self: Box<Self>) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        impl StreamTransport for LateForbidden {
            fn open(
                &self,
                _request: HttpRequest,
                sink: Arc<dyn StreamSink>,
            ) -> Box<dyn StreamTask> {
                *self.sink.lock().unwrap() = Some(sink);
                Box::new(LateTask(Arc::clone(&self.cancelled)))
            }
        }
        let transport = Arc::new(LateForbidden {
            sink: Mutex::new(None),
            cancelled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        });
        let clock = Hold::new();
        let seen = Seen::default();
        let handle = start_listen(
            || HttpRequest::get("http://127.0.0.1:19000/live.json"),
            transport.clone(),
            clock.clone(),
            ReconnectPolicy::default(),
            seen.clone().listener(),
        );
        let sink = transport
            .sink
            .lock()
            .unwrap()
            .clone()
            .expect("open kept its sink");
        sink.head(403);
        assert!(
            transport.cancelled.load(Ordering::SeqCst),
            "the revoked stream was cancelled without the caller going off"
        );
        let entries = seen.entries();
        assert_eq!(
            entries.last().map(|(_, status)| *status),
            Some(ListenStatus::Revoked)
        );
        handle.off();
    }

    #[test]
    fn a_stream_revoked_inside_open_is_cancelled_once_stored() {
        struct SyncForbidden {
            cancelled: Arc<std::sync::atomic::AtomicBool>,
        }
        struct SyncTask(Arc<std::sync::atomic::AtomicBool>);
        impl StreamTask for SyncTask {
            fn cancel(self: Box<Self>) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        impl StreamTransport for SyncForbidden {
            fn open(
                &self,
                _request: HttpRequest,
                sink: Arc<dyn StreamSink>,
            ) -> Box<dyn StreamTask> {
                sink.head(403);
                sink.end();
                Box::new(SyncTask(Arc::clone(&self.cancelled)))
            }
        }
        let transport = Arc::new(SyncForbidden {
            cancelled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        });
        let clock = Hold::new();
        let seen = Seen::default();
        let handle = start_listen(
            || HttpRequest::get("http://127.0.0.1:19000/live.json"),
            transport.clone(),
            clock.clone(),
            ReconnectPolicy::default(),
            seen.clone().listener(),
        );
        assert!(
            transport.cancelled.load(Ordering::SeqCst),
            "the stream revoked inside open was cancelled once stored"
        );
        let entries = seen.entries();
        assert_eq!(
            entries.last().map(|(_, status)| *status),
            Some(ListenStatus::Revoked),
            "{entries:?}"
        );
        handle.off();
    }

    #[test]
    fn a_stream_the_app_may_not_open_is_revoked() {
        struct Ungranted;
        impl StreamTransport for Ungranted {
            fn open(
                &self,
                _request: HttpRequest,
                sink: Arc<dyn StreamSink>,
            ) -> Box<dyn StreamTask> {
                sink.failed("127.0.0.1 is not granted".to_owned());
                Box::new(NoTask)
            }
        }
        let clock = Hold::new();
        let seen = Seen::default();
        let handle = start_listen(
            || HttpRequest::get("http://127.0.0.1:19000/live.json"),
            Arc::new(Ungranted),
            clock.clone(),
            ReconnectPolicy::default(),
            seen.clone().listener(),
        );
        let last = seen.entries().last().map(|(_, status)| *status);
        assert_eq!(last, Some(ListenStatus::Revoked));
        handle.off();
    }

    #[test]
    fn a_patch_updates_the_reported_value_in_place() {
        let transport = Scripted::with_scripts(vec![frames(&[
            "event: put\ndata: {\"path\":\"/\",\"data\":{\"c\":{\"bar\":2}}}\n\n",
            "event: patch\ndata: {\"path\":\"/c\",\"data\":{\"foo\":3}}\n\n",
        ])]);
        let clock = Hold::new();
        let seen = Seen::default();
        let handle = start_listen(
            || HttpRequest::get("http://127.0.0.1:19000/live.json"),
            transport,
            clock,
            ReconnectPolicy::default(),
            seen.clone().listener(),
        );
        let entries = seen.entries();
        assert_eq!(
            entries.last().map(|(value, _)| value.clone()),
            Some(Some(json!({"c": {"bar": 2, "foo": 3}}))),
            "{entries:?}"
        );
        handle.off();
    }

    struct Answers {
        statuses: Mutex<Vec<u16>>,
        opens: AtomicU32,
        cancels: Arc<AtomicU32>,
    }

    struct CountedTask(Arc<AtomicU32>);

    impl StreamTask for CountedTask {
        fn cancel(self: Box<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl Answers {
        fn new(statuses: &[u16]) -> Arc<Self> {
            Arc::new(Self {
                statuses: Mutex::new(statuses.to_vec()),
                opens: AtomicU32::new(0),
                cancels: Arc::default(),
            })
        }
    }

    impl StreamTransport for Answers {
        fn open(&self, _request: HttpRequest, sink: Arc<dyn StreamSink>) -> Box<dyn StreamTask> {
            self.opens.fetch_add(1, Ordering::SeqCst);
            let status = self.statuses.lock().unwrap().remove(0);
            sink.head(status);
            Box::new(CountedTask(Arc::clone(&self.cancels)))
        }
    }

    fn listen_to(transport: Arc<Answers>, clock: Arc<Hold>, seen: &Seen) -> ListenHandle {
        start_listen(
            || HttpRequest::get("http://127.0.0.1:19000/live.json"),
            transport,
            clock,
            ReconnectPolicy::default(),
            seen.clone().listener(),
        )
    }

    #[test]
    fn a_server_error_or_a_quota_refusal_reconnects() {
        for status in [429, 500, 503] {
            let transport = Answers::new(&[status, 200]);
            let clock = Hold::new();
            let seen = Seen::default();
            let handle = listen_to(transport.clone(), clock.clone(), &seen);
            assert_eq!(
                seen.entries().last().map(|(_, status)| *status),
                Some(ListenStatus::Reconnecting { attempt: 1 }),
                "{status}"
            );
            assert_eq!(transport.cancels.load(Ordering::SeqCst), 1, "{status}");
            clock.release_all();
            assert_eq!(
                seen.entries().last().map(|(_, status)| *status),
                Some(ListenStatus::Live),
                "{status}"
            );
            handle.off();
        }
    }

    #[derive(Default)]
    struct Waits(Mutex<Vec<u64>>);

    impl ReconnectClock for Waits {
        fn after(&self, delay_ms: u64, _fire: Box<dyn FnOnce() + Send>) {
            self.0.lock().unwrap().push(delay_ms);
        }
    }

    struct Busy(Duration);

    impl StreamTransport for Busy {
        fn open(&self, _request: HttpRequest, sink: Arc<dyn StreamSink>) -> Box<dyn StreamTask> {
            sink.retry_after(self.0);
            sink.head(503);
            Box::new(NoTask)
        }
    }

    #[test]
    fn the_wait_is_at_least_what_the_server_asked_for_up_to_an_hour() {
        for (asked, waited) in [
            (Duration::from_millis(10), 1_000),
            (Duration::from_secs(7), 7_000),
            (Duration::from_secs(86_400), 3_600_000),
        ] {
            let clock = Arc::new(Waits::default());
            let handle = start_listen(
                || HttpRequest::get("http://127.0.0.1:19000/live.json"),
                Arc::new(Busy(asked)),
                clock.clone(),
                ReconnectPolicy::default(),
                Seen::default().listener(),
            );
            assert_eq!(clock.0.lock().unwrap().last(), Some(&waited));
            handle.off();
        }
    }

    #[test]
    fn a_stream_that_goes_quiet_is_dropped_and_reopened() {
        let transport = Answers::new(&[200, 200]);
        let clock = Hold::new();
        let seen = Seen::default();
        let handle = listen_to(transport.clone(), clock.clone(), &seen);
        for _ in 0..QUIET_CHECKS {
            clock.release_all();
        }
        assert_eq!(
            seen.entries().last().map(|(_, status)| *status),
            Some(ListenStatus::Reconnecting { attempt: 1 })
        );
        assert_eq!(transport.cancels.load(Ordering::SeqCst), 1);
        clock.release_all();
        assert_eq!(transport.opens.load(Ordering::SeqCst), 2);
        handle.off();
    }

    struct Runs(AtomicU32);

    impl ReconnectClock for Runs {
        fn after(&self, _delay_ms: u64, _fire: Box<dyn FnOnce() + Send>) {}

        fn schedule(&self, _delay_ms: u64, _fire: Box<dyn FnOnce() + Send>) -> bool {
            self.0
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                    left.checked_sub(1)
                })
                .is_ok()
        }
    }

    #[test]
    fn a_listener_whose_wait_cannot_start_ends_as_revoked() {
        for (waits, opens) in [(0, 0), (1, 1)] {
            let transport = Answers::new(&[503]);
            let seen = Seen::default();
            let handle = start_listen(
                || HttpRequest::get("http://127.0.0.1:19000/live.json"),
                transport.clone(),
                Arc::new(Runs(AtomicU32::new(waits))),
                ReconnectPolicy::default(),
                seen.clone().listener(),
            );
            assert_eq!(
                seen.entries().last().map(|(_, status)| *status),
                Some(ListenStatus::Revoked),
                "{waits}"
            );
            assert_eq!(transport.opens.load(Ordering::SeqCst), opens, "{waits}");
            handle.off();
        }
    }

    #[test]
    fn without_an_engine_the_thread_clock_fires_on_its_own_named_thread() {
        let (sent, received) = std::sync::mpsc::channel();
        assert!(ThreadReconnect.schedule(
            1,
            Box::new(move || {
                sent.send(std::thread::current().name().map(str::to_owned))
                    .unwrap();
            }),
        ));
        let name = received.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(name.as_deref(), Some("nsh-firebase-reconnect"));
    }

    #[test]
    fn a_listener_that_panics_does_not_end_the_stream() {
        let transport = Scripted::with_scripts(vec![
            frames(&["event: put\ndata: {\"path\":\"/\",\"data\":{\"a\":1}}\n\n"]),
            frames(&["event: put\ndata: {\"path\":\"/\",\"data\":{\"a\":2}}\n\n"]),
        ]);
        let clock = Hold::new();
        let seen = Seen::default();
        let record = seen.clone().listener();
        let handle = start_listen(
            || HttpRequest::get("http://127.0.0.1:19000/live.json"),
            transport.clone(),
            clock.clone(),
            ReconnectPolicy::default(),
            Arc::new(move |value, status| {
                record(value, status);
                panic!("the caller's listener failed");
            }),
        );
        clock.release_all();
        assert_eq!(transport.opens().len(), 2);
        assert_eq!(
            seen.entries().last().map(|(value, _)| value.clone()),
            Some(Some(json!({"a": 2})))
        );
        handle.off();
    }
}
