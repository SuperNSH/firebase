use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::pin;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::time::Duration;

use nsh_core::element::engine_id;
use nsh_core::prelude::{Owner, spawn, timer};
use nsh_core::storage::Storage;
use nsh_core::time::unix_ms;
use nsh_firebase_core::{
    AppCheckTokenRequest, FirebaseApp, FirebaseError, LogLevel, Subscription,
    error::{APP_DELETED, INVALID_ARGUMENT, UNAVAILABLE},
    lock,
    logging::log,
    random_bytes,
    saved::{cache_room, newest_that_fit, remove_saved_without_writes, token_subject},
    stream::{Connection, SocketMessage, StreamEvent, StreamRequest, StreamTransport},
    wire_gen::codes::database as codes,
};
use serde_json::{Value as Json, json};
use tokio::sync::oneshot;

use crate::endpoint::{Endpoint, firebase_namespace};
use crate::engine::{
    Done, EngineListener, EventType, GetDone, Output, PutAction, SavedNode, SavedWrite, SyncEngine,
    status_error,
};
use crate::long_poll;
use crate::node::{Node, Path};
use crate::query::QueryParams;

const MIN_DELAY_MS: f64 = 1_000.0;
const MAX_DELAY_MS: f64 = 300_000.0;
const DELAY_GROWTH: f64 = 1.3;
const STEADY_MS: f64 = 30_000.0;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const PING_INTERVAL: Duration = Duration::from_secs(45);
const GET_CONNECT: Duration = Duration::from_secs(3);
const GET_TIMEOUT: Duration = Duration::from_secs(30);
const SAVE_DELAY: Duration = Duration::from_millis(500);
const MAX_FRAME_BYTES: usize = 16_384;
// why: NSH Storage holds 5 MiB for the whole app.
const MAX_SAVED_BYTES: usize = 2 * 1024 * 1024;

pub(crate) type ManualToken = Arc<Mutex<Option<String>>>;

pub(crate) struct Registration {
    pub path: Path,
    pub query: QueryParams,
    pub listener: Rc<EngineListener>,
    pub kept: bool,
}

impl Registration {
    fn is_for(&self, path: &[String], query: &QueryParams) -> bool {
        self.path == path && self.query.id() == query.id()
    }
}

pub(crate) struct Link {
    app: Arc<FirebaseApp>,
    endpoint: Endpoint,
    manual_token: ManualToken,
    sockets: Arc<dyn StreamTransport>,
    engine: RefCell<SyncEngine>,
    registrations: RefCell<Vec<(u64, Registration)>>,
    next_registration: Cell<u64>,
    stops: RefCell<Vec<Subscription>>,
    host: RefCell<String>,
    outbox: RefCell<Vec<String>>,
    waker: RefCell<Option<Waker>>,
    run: Cell<u64>,
    busy: Cell<bool>,
    paused: Cell<bool>,
    disposed: Cell<bool>,
    flushing: Cell<bool>,
    force_token: Cell<bool>,
    retrying: Cell<bool>,
    delay_ms: Cell<f64>,
    attempted_at: Cell<f64>,
    connected_at: Cell<Option<f64>>,
    awaiting_pong: Cell<bool>,
    answers_pings: Cell<bool>,
    saving: Cell<bool>,
    saved_for: RefCell<Option<String>>,
    max_saved_bytes: Cell<usize>,
}

pub(crate) fn offline() -> FirebaseError {
    FirebaseError::new(codes::UNAVAILABLE, "the client is offline")
}

pub(crate) fn detached(work: impl Future<Output = ()> + 'static) {
    // why: NSH cancels a task with its component, and a connection outlives every component.
    Owner::detached().run(|| spawn(work));
}

pub(crate) fn split_frames(message: String) -> Vec<String> {
    if message.len() <= MAX_FRAME_BYTES {
        return vec![message];
    }
    let mut parts = Vec::new();
    let mut rest = message.as_str();
    while !rest.is_empty() {
        let mut end = rest.len().min(MAX_FRAME_BYTES);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (part, tail) = rest.split_at(end);
        parts.push(part.to_owned());
        rest = tail;
    }
    parts.insert(0, parts.len().to_string());
    parts
}

fn random_fraction() -> f64 {
    let mut bytes = [0_u8; 4];
    random_bytes(&mut bytes);
    f64::from(u32::from_le_bytes(bytes)) / f64::from(u32::MAX)
}

impl Link {
    pub(crate) fn new(
        app: Arc<FirebaseApp>,
        endpoint: Endpoint,
        manual_token: ManualToken,
        sockets: Arc<dyn StreamTransport>,
    ) -> Rc<Self> {
        let link = Rc::new(Self {
            host: RefCell::new(endpoint.host.clone()),
            app: Arc::clone(&app),
            endpoint,
            manual_token,
            sockets,
            engine: RefCell::new(SyncEngine::new(|| unix_ms() as i64)),
            registrations: RefCell::default(),
            next_registration: Cell::new(0),
            stops: RefCell::default(),
            outbox: RefCell::default(),
            waker: RefCell::default(),
            run: Cell::new(0),
            busy: Cell::new(false),
            paused: Cell::new(false),
            disposed: Cell::new(false),
            flushing: Cell::new(false),
            force_token: Cell::new(false),
            retrying: Cell::new(false),
            delay_ms: Cell::new(MIN_DELAY_MS),
            attempted_at: Cell::new(0.0),
            connected_at: Cell::new(None),
            awaiting_pong: Cell::new(false),
            answers_pings: Cell::new(false),
            saving: Cell::new(false),
            saved_for: RefCell::default(),
            max_saved_bytes: Cell::new(MAX_SAVED_BYTES),
        });
        let with = |act: fn(&Rc<Link>, Option<&str>)| {
            let link: Weak<Link> = Rc::downgrade(&link);
            move |token: Option<&str>| {
                if let Some(link) = link.upgrade() {
                    act(&link, token);
                }
            }
        };
        let changed = app.on_auth_token_changed(with(Link::token_changed));
        let deleted = with(|link, _| link.dispose());
        let disposed = app.on_delete(move || deleted(None));
        link.stops.borrow_mut().extend([changed, disposed]);
        link
    }

    pub(crate) fn server_time_offset(&self) -> i64 {
        self.engine.borrow().server_time_offset
    }

    pub(crate) fn act<T>(self: &Rc<Self>, work: impl FnOnce(&mut SyncEngine) -> T) -> T {
        let result = work(&mut self.engine.borrow_mut());
        self.flush();
        result
    }

    pub(crate) fn release(self: &Rc<Self>, work: impl FnOnce(&mut SyncEngine) + 'static) {
        if let Ok(mut engine) = self.engine.try_borrow_mut() {
            work(&mut engine);
        } else {
            let link = Rc::clone(self);
            detached(async move { link.act(work) });
            return;
        }
        self.flush();
    }

    pub(crate) fn next_registration(&self) -> u64 {
        let id = self.next_registration.get() + 1;
        self.next_registration.set(id);
        id
    }

    pub(crate) fn add(self: &Rc<Self>, id: u64, registration: Registration) {
        let (path, query) = (registration.path.clone(), registration.query.clone());
        let listener = Rc::clone(&registration.listener);
        self.registrations.borrow_mut().push((id, registration));
        self.act(|engine| engine.add_listener(&path, &query, &listener));
    }

    pub(crate) fn register(self: &Rc<Self>, id: u64, registration: Registration) -> Subscription {
        self.add(id, registration);
        let link = Rc::downgrade(self);
        Subscription::new(move || {
            if let Some(link) = link.upgrade() {
                link.unregister(id);
            }
        })
    }

    pub(crate) fn unregister(self: &Rc<Self>, id: u64) {
        let found = {
            let mut known = self.registrations.borrow_mut();
            let index = known.iter().position(|(known, _)| *known == id);
            index.map(|index| known.remove(index).1)
        };
        if let Some(Registration {
            path,
            query,
            listener,
            ..
        }) = found
        {
            self.release(move |engine| engine.remove_listener(&path, &query, &listener));
        }
    }

    fn matching(&self, matches: impl Fn(&Registration) -> bool) -> Vec<u64> {
        self.registrations
            .borrow()
            .iter()
            .filter(|(_, known)| matches(known))
            .map(|(id, _)| *id)
            .collect()
    }

    pub(crate) fn off(
        self: &Rc<Self>,
        path: &[String],
        query: &QueryParams,
        kind: Option<EventType>,
    ) {
        let ids = self.matching(|known| {
            !known.kept
                && known.is_for(path, query)
                && kind.is_none_or(|kind| kind == known.listener.kind)
        });
        for id in ids {
            self.unregister(id);
        }
    }

    pub(crate) fn kept(&self, path: &[String], query: &QueryParams) -> Option<u64> {
        self.matching(|known| known.kept && known.is_for(path, query))
            .first()
            .copied()
    }

    pub(crate) fn token_changed(self: &Rc<Self>, token: Option<&str>) {
        let current = lock(&self.manual_token)
            .clone()
            .or_else(|| token.map(str::to_owned));
        let subject = token_subject(current.as_deref());
        let other = self
            .saved_for
            .borrow()
            .as_ref()
            .is_some_and(|known| *known != subject);
        self.act(|engine| engine.change_auth(current));
        if other {
            let previous = self.storage_key();
            self.load(subject);
            if let (Some(previous), Some(current)) = (previous, self.storage_key()) {
                Storage::remove_item(&previous);
                remove_saved_without_writes(&self.storage_prefix(), &current);
            }
        }
    }

    pub(crate) fn manual_token_changed(self: &Rc<Self>) {
        let link = Rc::clone(self);
        detached(async move {
            let token = link.auth_token(false).await.ok().flatten();
            link.token_changed(token.as_deref());
        });
    }

    pub(crate) fn go_offline(self: &Rc<Self>) {
        self.paused.set(true);
        self.lost(self.run.get(), None);
    }

    pub(crate) fn go_online(self: &Rc<Self>) {
        self.paused.set(false);
        self.retrying.set(false);
        self.delay_ms.set(MIN_DELAY_MS);
        self.start();
    }

    pub(crate) async fn get(
        self: &Rc<Self>,
        path: &[String],
        query: &QueryParams,
    ) -> Result<Node, FirebaseError> {
        let (answer, answered) = oneshot::channel();
        let done: GetDone = Box::new(move |result| {
            let _ = answer.send(result);
        });
        let id = self.act(|engine| engine.get(path, query, done));
        let link = Rc::downgrade(self);
        detached(async move {
            timer(GET_CONNECT).await;
            let Some(connected) = link.upgrade().map(|link| link.engine.borrow().connected) else {
                return;
            };
            if connected {
                timer(GET_TIMEOUT).await;
            }
            if let Some(link) = link.upgrade() {
                link.act(|engine| engine.abandon_get(id, offline()));
            }
        });
        answered.await.unwrap_or_else(|_| Err(offline()))
    }

    pub(crate) async fn operation(
        self: &Rc<Self>,
        work: impl FnOnce(&mut SyncEngine, Done),
    ) -> Result<(), FirebaseError> {
        let (answer, answered) = oneshot::channel();
        let done: Done = Box::new(move |result| {
            let _ = answer.send(result);
        });
        self.act(|engine| work(engine, done));
        answered.await.unwrap_or_else(|_| Err(offline()))
    }

    pub(crate) async fn persist(self: &Rc<Self>, enabled: bool) {
        if self.engine.borrow().remembers == enabled {
            return;
        }
        self.engine.borrow_mut().remembers = enabled;
        if enabled {
            let token = match self.auth_token(false).await {
                Ok(token) => token,
                Err(_) => self.app.announced_auth_token().flatten(),
            };
            self.load(token_subject(token.as_deref()));
            return;
        }
        let key = self.storage_key();
        self.saved_for.take();
        self.engine.borrow_mut().forget_saved();
        if let Some(key) = key {
            Storage::remove_item(&key);
        }
    }

    pub(crate) fn limit_saved(self: &Rc<Self>, bytes: usize) {
        self.max_saved_bytes.set(bytes.min(MAX_SAVED_BYTES));
        self.schedule_save();
    }

    fn dispose(self: &Rc<Self>) {
        if self.disposed.get() {
            return;
        }
        let error = FirebaseError::new(APP_DELETED, "the app was deleted");
        self.engine.borrow_mut().fail(&error);
        self.paused.set(true);
        self.lost(self.run.get(), None);
        self.disposed.set(true);
        self.registrations.take();
        self.stops.take();
    }

    fn flush(self: &Rc<Self>) {
        if engine_id().is_none() || self.flushing.replace(true) {
            return;
        }
        loop {
            let outputs = self.engine.borrow_mut().take();
            if outputs.is_empty() {
                break;
            }
            for output in outputs {
                self.handle(output);
            }
        }
        self.flushing.set(false);
        self.schedule_save();
    }

    fn handle(self: &Rc<Self>, output: Output) {
        match output {
            Output::Send(message) => self.send(message.to_string()),
            Output::Connect => self.start(),
            Output::AppCheck => {
                let link = Rc::clone(self);
                detached(async move { link.refresh_app_check().await });
            }
            Output::Drop {
                refresh_token,
                stop,
            } => {
                if refresh_token {
                    self.force_token.set(true);
                }
                self.lost(self.run.get(), None);
                if stop {
                    let error =
                        FirebaseError::new(codes::UNAVAILABLE, "the server refused this client");
                    self.engine.borrow_mut().fail(&error);
                }
            }
            Output::Host(host) => {
                let followed = firebase_namespace(&self.endpoint.host).is_some()
                    && firebase_namespace(&host).is_some();
                if followed {
                    self.host.replace(host);
                }
            }
            Output::Warn(text) => log(LogLevel::Warn, "database", &text),
            Output::Run(run) => {
                if catch_unwind(AssertUnwindSafe(run)).is_err() {
                    log(LogLevel::Error, "database", "a database callback panicked");
                }
            }
            Output::Compute { id, update, input } => {
                let computed = catch_unwind(AssertUnwindSafe(|| update(&input)))
                    .unwrap_or_else(|_| Err(status_error("update_failed")));
                self.engine.borrow_mut().computed(id, computed);
            }
        }
    }

    fn start(self: &Rc<Self>) {
        if self.paused.get() || self.disposed.get() || self.busy.get() || self.retrying.get() {
            return;
        }
        let run = self.run.get() + 1;
        self.run.set(run);
        self.busy.set(true);
        self.attempted_at.set(unix_ms());
        let link = Rc::clone(self);
        detached(async move {
            let fatal = link.exchange(run).await;
            link.lost(run, fatal);
        });
        let link = Rc::downgrade(self);
        detached(async move {
            timer(CONNECT_TIMEOUT).await;
            if let Some(link) = link.upgrade()
                && !link.engine.borrow().connected
            {
                link.lost(run, None);
            }
        });
    }

    async fn exchange(self: &Rc<Self>, run: u64) -> Option<FirebaseError> {
        let auth = self.auth_token(self.force_token.get()).await.ok()?;
        let app_check = self
            .app
            .app_check_token(AppCheckTokenRequest::default())
            .await
            .ok()
            .flatten();
        if self.run.get() != run {
            return None;
        }
        self.force_token.set(false);
        self.engine.borrow_mut().set_credentials(auth, app_check);
        let mut connection = if long_poll::forced() {
            long_poll::connect(self.endpoint.long_poll_url(&self.host.borrow()))
        } else {
            let url = self.endpoint.socket_url(&self.host.borrow());
            self.sockets.socket(StreamRequest::new("GET", &url))
        };
        while let Some(event) = self.next(run, &mut connection).await {
            match event {
                StreamEvent::Text(text) => self.received(run, &text),
                StreamEvent::Failed(error) => {
                    let fatal = error.code == UNAVAILABLE || error.code == INVALID_ARGUMENT;
                    return fatal.then_some(error);
                }
                _ => {}
            }
        }
        None
    }

    async fn next(&self, run: u64, connection: &mut Connection) -> Option<StreamEvent> {
        std::future::poll_fn(|cx| {
            if self.run.get() != run {
                return Poll::Ready(None);
            }
            for text in self.outbox.take() {
                connection.send(SocketMessage::Text(text));
            }
            self.waker.replace(Some(cx.waker().clone()));
            pin!(connection.next()).poll(cx)
        })
        .await
    }

    fn received(self: &Rc<Self>, run: u64, text: &str) {
        if self.run.get() != run {
            return;
        }
        if self.awaiting_pong.replace(false) {
            self.answers_pings.set(true);
        }
        let was_connected = self.engine.borrow().connected;
        self.engine.borrow_mut().receive(text);
        if !was_connected && self.engine.borrow().connected {
            self.settled(run);
        }
        self.flush();
    }

    fn settled(self: &Rc<Self>, run: u64) {
        log(LogLevel::Debug, "database", "connected");
        self.connected_at.set(Some(unix_ms()));
        self.awaiting_pong.set(false);
        self.answers_pings.set(false);
        let link = Rc::downgrade(self);
        detached(async move {
            loop {
                timer(PING_INTERVAL).await;
                let Some(link) = link.upgrade() else { return };
                if link.run.get() != run {
                    return;
                }
                if link.awaiting_pong.replace(true) && link.answers_pings.get() {
                    link.lost(run, None);
                    return;
                }
                link.send(json!({ "t": "c", "d": { "t": "p", "d": {} } }).to_string());
            }
        });
    }

    fn send(&self, message: String) {
        self.outbox.borrow_mut().extend(split_frames(message));
        let waker = self.waker.take();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn lost(self: &Rc<Self>, run: u64, fatal: Option<FirebaseError>) {
        if self.run.get() != run {
            return;
        }
        log(LogLevel::Debug, "database", "disconnected");
        self.run.set(run + 1);
        self.busy.set(false);
        self.retrying.set(false);
        self.outbox.take();
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
        self.engine.borrow_mut().lost();
        if let Some(error) = fatal {
            log(LogLevel::Error, "database", &error.to_string());
            self.engine.borrow_mut().fail(&error);
        } else if !self.paused.get() && !self.disposed.get() {
            self.schedule_retry();
        }
        self.flush();
    }

    fn schedule_retry(self: &Rc<Self>) {
        let now = unix_ms();
        if self
            .connected_at
            .take()
            .is_some_and(|at| now - at > STEADY_MS)
        {
            self.delay_ms.set(MIN_DELAY_MS);
        }
        let delay = self.delay_ms.get();
        let wait = random_fraction() * (delay - (now - self.attempted_at.get())).max(0.0);
        self.delay_ms.set((delay * DELAY_GROWTH).min(MAX_DELAY_MS));
        self.retrying.set(true);
        let run = self.run.get();
        let link = Rc::downgrade(self);
        detached(async move {
            timer(Duration::from_millis(wait as u64)).await;
            if let Some(link) = link.upgrade()
                && link.run.get() == run
            {
                link.retrying.set(false);
                link.start();
                link.flush();
            }
        });
    }

    async fn auth_token(&self, force_refresh: bool) -> Result<Option<String>, FirebaseError> {
        let manual = lock(&self.manual_token).clone();
        match manual {
            Some(token) => Ok(Some(token)),
            None => self.app.auth_token(force_refresh).await,
        }
    }

    async fn refresh_app_check(self: &Rc<Self>) {
        let request = AppCheckTokenRequest {
            force_refresh: true,
            ..AppCheckTokenRequest::default()
        };
        if let Ok(Some(token)) = self.app.app_check_token(request).await {
            self.act(|engine| engine.change_app_check(token));
        }
    }

    fn storage_prefix(&self) -> String {
        let Endpoint {
            host, namespace, ..
        } = &self.endpoint;
        let namespace = namespace.as_deref().unwrap_or_default();
        format!(
            "nsh.firebase.database.{}.{host}.{namespace}.",
            self.app.name
        )
    }

    fn storage_key(&self) -> Option<String> {
        let subject = self.saved_for.borrow().clone()?;
        Some(format!("{}{subject}", self.storage_prefix()))
    }

    fn load(self: &Rc<Self>, subject: String) {
        self.engine.borrow_mut().forget_saved();
        self.saved_for.replace(Some(subject));
        let Some(text) = self.storage_key().and_then(|key| Storage::get_item(&key)) else {
            return;
        };
        match serde_json::from_str::<Json>(&text) {
            Ok(saved) => {
                let (nodes, writes) = saved_state(&saved);
                self.act(|engine| engine.restore(nodes, writes));
            }
            Err(_) => log(
                LogLevel::Warn,
                "database",
                "the saved data could not be read",
            ),
        }
    }

    fn schedule_save(self: &Rc<Self>) {
        let wanted = self.engine.borrow().remembers && self.saved_for.borrow().is_some();
        if !wanted || self.disposed.get() || self.saving.replace(true) {
            return;
        }
        let link = Rc::downgrade(self);
        detached(async move {
            timer(SAVE_DELAY).await;
            if let Some(link) = link.upgrade() {
                link.saving.set(false);
                link.save();
            }
        });
    }

    fn save(&self) {
        let Some(key) = self.storage_key() else {
            return;
        };
        let (nodes, writes) = self.engine.borrow_mut().save();
        let room = cache_room(&key, self.max_saved_bytes.get());
        let text = fitted_text(&nodes, &writes, room);
        if Storage::set_item(key, text).is_err() {
            log(
                LogLevel::Warn,
                "database",
                "the data could not be saved on this device",
            );
        }
    }
}

fn node_json(node: &SavedNode) -> Json {
    json!({ "path": node.path, "id": node.id, "data": node.data })
}

fn fitted_text(nodes: &[SavedNode], writes: &[SavedWrite], room: usize) -> String {
    let lengths: Vec<usize> = nodes
        .iter()
        .map(|node| node_json(node).to_string().len())
        .collect();
    let empty = state_text(&[], writes).len();
    let first = newest_that_fit(&lengths, room.saturating_sub(empty));
    state_text(&nodes[first..], writes)
}

fn state_text(nodes: &[SavedNode], writes: &[SavedWrite]) -> String {
    let nodes: Vec<Json> = nodes.iter().map(node_json).collect();
    let writes: Vec<Json> = writes
        .iter()
        .map(|write| {
            json!({ "action": write.action.wire(), "path": write.path, "data": write.data })
        })
        .collect();
    json!({ "nodes": nodes, "writes": writes }).to_string()
}

fn saved_state(saved: &Json) -> (Vec<SavedNode>, Vec<SavedWrite>) {
    let list = |name: &str| saved[name].as_array().cloned().unwrap_or_default();
    let text = |json: &Json, name: &str| json[name].as_str().unwrap_or_default().to_owned();
    let nodes = list("nodes")
        .iter()
        .map(|node| SavedNode {
            path: text(node, "path"),
            id: text(node, "id"),
            data: node["data"].clone(),
        })
        .collect();
    let writes = list("writes")
        .iter()
        .map(|write| SavedWrite {
            action: if write["action"] == "m" {
                PutAction::Merge
            } else {
                PutAction::Set
            },
            path: text(write, "path"),
            data: write["data"].clone(),
        })
        .collect();
    (nodes, writes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_message_is_counted_and_split_between_characters() {
        let parts = split_frames("é".repeat(MAX_FRAME_BYTES));
        assert_eq!(parts[0], (parts.len() - 1).to_string());
        assert!(parts.iter().all(|part| part.len() <= MAX_FRAME_BYTES));
        assert_eq!(parts[1..].concat(), "é".repeat(MAX_FRAME_BYTES));
        assert_eq!(split_frames("short".to_owned()), ["short"]);
    }

    #[test]
    fn only_the_newest_data_that_fits_is_saved() {
        let nodes: Vec<SavedNode> = ["/old", "/new"]
            .iter()
            .map(|path| SavedNode {
                path: (*path).to_owned(),
                id: "default".to_owned(),
                data: json!("x".repeat(100)),
            })
            .collect();
        let whole = fitted_text(&nodes, &[], usize::MAX);
        let kept = fitted_text(&nodes, &[], whole.len() - 1);
        assert!(kept.contains("/new") && !kept.contains("/old"));
        assert!(kept.len() < whole.len());
    }

    #[test]
    fn saved_state_reads_back() {
        let nodes = vec![SavedNode {
            path: "/a".to_owned(),
            id: "default".to_owned(),
            data: json!({ "b": 1 }),
        }];
        let writes = vec![SavedWrite {
            action: PutAction::Merge,
            path: "/a".to_owned(),
            data: json!({ "c": 2 }),
        }];
        let text = state_text(&nodes, &writes);
        let saved: Json = serde_json::from_str(&text).unwrap();
        assert_eq!(saved_state(&saved), (nodes, writes));
    }
}
