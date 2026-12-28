use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, VecDeque},
    future::Future,
    pin::{Pin, pin},
    rc::{Rc, Weak},
    task::Poll,
    time::Duration,
};

use nsh_core::{
    element::engine_id,
    prelude::{Owner, spawn, timer},
};
use nsh_firebase_core::{FirebaseError, LogLevel, Subscription, logging::log, random_bytes};
use serde_json::{Value as JsonValue, json};
use tokio::sync::oneshot;

use crate::{
    cache::{BatchMeta, Overlaid},
    channel::{ChannelHandler, ListenChannel},
    engine::{LiveEngine, Outcome, Raised},
    firestore::Firestore,
    matcher::{LiveDoc, LiveTarget},
    queue::{applied, creates, increment_targets, transaction_closed, transient},
    wire::{ALREADY_EXISTS, CANCELLED, PERMISSION_DENIED, UNAVAILABLE},
};

const FIRST_NEW_BATCH: u64 = 1 << 32;
const FIRST_DELAY_MS: f64 = 1_000.0;
const DELAY_FACTOR: f64 = 1.5;
const MAX_DELAY_MS: f64 = 60_000.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListenStats {
    pub listeners: usize,
    pub targets: usize,
    pub documents: usize,
    pub pending_writes: usize,
    pub connected: bool,
}

pub(crate) type Next = Rc<dyn Fn(Raised)>;
pub(crate) type Failed = Rc<dyn Fn(FirebaseError)>;
type SyncListener = (u64, Rc<dyn Fn()>);

struct Listening {
    target: LiveTarget,
    next: Next,
    error: Failed,
}

struct Queued {
    id: u64,
    user: Option<String>,
    writes: Vec<JsonValue>,
    meta: BatchMeta,
    done: Option<oneshot::Sender<Result<(), FirebaseError>>>,
}

pub(crate) struct Live {
    me: Weak<Live>,
    firestore: Firestore,
    engine: RefCell<LiveEngine>,
    listeners: RefCell<BTreeMap<i64, Listening>>,
    in_sync: RefCell<Vec<SyncListener>>,
    queue: RefCell<VecDeque<Queued>>,
    waiters: RefCell<Vec<(BTreeSet<u64>, oneshot::Sender<()>)>>,
    channel: RefCell<Option<Rc<ListenChannel>>>,
    kick: RefCell<Option<oneshot::Sender<()>>>,
    held: RefCell<Vec<oneshot::Sender<()>>>,
    pumping: Cell<bool>,
    next_target: Cell<i64>,
    next_batch: Cell<u64>,
    next_restored: Cell<u64>,
    next_sync: Cell<u64>,
    enabled: Cell<bool>,
}

thread_local! {
    static LIVES: RefCell<Vec<Rc<Live>>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn live_of(firestore: &Firestore) -> Rc<Live> {
    if let Some(live) = existing_live(firestore) {
        return live;
    }
    let live = Rc::new_cyclic(|me| Live {
        me: me.clone(),
        firestore: firestore.clone(),
        engine: RefCell::new(LiveEngine::new(&firestore.database_name())),
        listeners: RefCell::new(BTreeMap::new()),
        in_sync: RefCell::new(Vec::new()),
        queue: RefCell::new(VecDeque::new()),
        waiters: RefCell::new(Vec::new()),
        channel: RefCell::new(None),
        kick: RefCell::new(None),
        held: RefCell::new(Vec::new()),
        pumping: Cell::new(false),
        next_target: Cell::new(0),
        next_batch: Cell::new(FIRST_NEW_BATCH),
        next_restored: Cell::new(0),
        next_sync: Cell::new(0),
        enabled: Cell::new(true),
    });
    LIVES.with_borrow_mut(|lives| lives.push(Rc::clone(&live)));
    live
}

pub(crate) fn existing_live(firestore: &Firestore) -> Option<Rc<Live>> {
    LIVES.with_borrow(|lives| {
        lives
            .iter()
            .find(|live| live.firestore == *firestore)
            .cloned()
    })
}

pub(crate) fn forget_live(firestore: &Firestore) -> Option<Rc<Live>> {
    LIVES.with_borrow_mut(|lives| {
        let index = lives.iter().position(|live| live.firestore == *firestore)?;
        Some(lives.remove(index))
    })
}

fn wire_target(database_name: &str, target: &LiveTarget) -> JsonValue {
    match target {
        LiveTarget::Document(path) => {
            let name = format!("{database_name}/documents/{path}");
            json!({ "documents": { "documents": [name] } })
        }
        LiveTarget::Query { parent, query, .. } => {
            let mut name = format!("{database_name}/documents");
            if !parent.is_empty() {
                name = format!("{name}/{parent}");
            }
            json!({ "query": { "parent": name, "structuredQuery": query } })
        }
    }
}

struct Handler(Weak<Live>);

impl ChannelHandler for Handler {
    fn message(&self, message: &JsonValue) {
        if let Some(live) = self.0.upgrade() {
            live.reached();
            let outcome = live.engine.borrow_mut().watch(message);
            live.deliver(outcome);
        }
    }

    fn failed(&self) {
        if let Some(live) = self.0.upgrade() {
            live.unreachable();
        }
    }

    fn restarted(&self) {
        if let Some(live) = self.0.upgrade() {
            live.engine.borrow_mut().restart();
        }
    }

    fn resume_token(&self, id: i64) -> Option<String> {
        let live = self.0.upgrade()?;
        live.engine.borrow().resume_token(id)
    }
}

impl Live {
    pub(crate) fn network_enabled(&self) -> bool {
        self.enabled.get()
    }

    pub(crate) fn overlay(&self, path: &str, doc: Option<LiveDoc>) -> Overlaid {
        self.engine.borrow().overlay(path, doc)
    }

    pub(crate) fn written_paths(&self) -> Vec<String> {
        self.engine.borrow().written_paths()
    }

    pub(crate) fn listen(
        &self,
        target: LiveTarget,
        include_metadata_changes: bool,
        next: Next,
        error: Failed,
    ) -> Result<Subscription, FirebaseError> {
        self.firestore.assert_running()?;
        if engine_id().is_none() {
            return Err(FirebaseError::new(
                UNAVAILABLE,
                "a Firestore listener needs a running NSH app",
            ));
        }
        let id = self.next_target.get() + 2;
        self.next_target.set(id);
        let wire = wire_target(&self.firestore.database_name(), &target);
        self.firestore.follow_user();
        let unsettled = self.firestore.user().is_none();
        let seeded = self.firestore.cached_docs(&target);
        let outcome = self.engine.borrow_mut().listen_seeded(
            id,
            target.clone(),
            include_metadata_changes,
            seeded,
        );
        if unsettled {
            self.seed_later(id, target.clone());
        }
        let listening = Listening {
            target,
            next,
            error,
        };
        self.listeners.borrow_mut().insert(id, listening);
        self.deliver(outcome);
        if self.enabled.get() && self.listeners.borrow().contains_key(&id) {
            self.connect().add(id, wire);
        }
        let me = self.me.clone();
        Ok(Subscription::new(move || {
            if let Some(live) = me.upgrade() {
                live.stop(id);
            }
        }))
    }

    fn seed_later(&self, id: i64, target: LiveTarget) {
        let me = self.me.clone();
        let firestore = self.firestore.clone();
        // why: NSH cancels a task with its component, and the listener is the app's to stop.
        Owner::detached().run(|| {
            spawn(async move {
                firestore.settle_user().await;
                let Some(live) = me.upgrade() else {
                    return;
                };
                if !live.listeners.borrow().contains_key(&id) {
                    return;
                }
                let docs = firestore.cached_docs(&target);
                let outcome = live.engine.borrow_mut().seed(id, docs);
                live.deliver(outcome);
            })
        });
    }

    pub(crate) fn on_snapshots_in_sync(
        &self,
        callback: Rc<dyn Fn()>,
    ) -> Result<Subscription, FirebaseError> {
        self.firestore.assert_running()?;
        let id = self.next_sync.get() + 1;
        self.next_sync.set(id);
        self.in_sync.borrow_mut().push((id, Rc::clone(&callback)));
        callback();
        let me = self.me.clone();
        Ok(Subscription::new(move || {
            if let Some(live) = me.upgrade() {
                live.in_sync.borrow_mut().retain(|(known, _)| *known != id);
            }
        }))
    }

    pub(crate) async fn write(&self, writes: Vec<JsonValue>) -> Result<(), FirebaseError> {
        self.firestore.assert_running()?;
        if writes.is_empty() {
            return Ok(());
        }
        let hosted = engine_id().is_some();
        self.firestore.follow_user();
        if hosted {
            self.adopt();
        }
        let id = self.next_id();
        let meta = BatchMeta::new();
        let (done, finished) = oneshot::channel();
        self.queue.borrow_mut().push_back(Queued {
            id,
            user: self.firestore.user(),
            writes: writes.clone(),
            meta: meta.clone(),
            done: Some(done),
        });
        let outcome = self.engine.borrow_mut().write(id, &writes);
        self.deliver(outcome);
        self.firestore.update_cache(|cache| {
            cache.add_pending(id, writes.clone());
            cache.set_meta(id, meta);
        });
        self.firestore.save_writes();
        if hosted {
            self.pump();
        } else {
            self.send_from_caller(id, writes).await;
        }
        finished.await.unwrap_or_else(|_| Err(terminated()))
    }

    // why: without a running NSH app nothing can spawn the queue, so the caller's future sends its own write.
    async fn send_from_caller(&self, id: u64, writes: Vec<JsonValue>) {
        loop {
            while !self.enabled.get() {
                let (resume, resumed) = oneshot::channel();
                self.held.borrow_mut().push(resume);
                if resumed.await.is_err() {
                    return;
                }
            }
            self.firestore.settle_user().await;
            if self.firestore.is_terminated() {
                return;
            }
            if self.enabled.get() {
                break;
            }
        }
        self.claim();
        let user = self
            .queue
            .borrow()
            .iter()
            .find(|queued| queued.id == id)
            .and_then(|queued| queued.user.clone());
        let result = self
            .firestore
            .commit_as(user.as_deref(), writes, None)
            .await;
        self.finish(id, result);
    }

    fn next_id(&self) -> u64 {
        let id = self.next_batch.get() + 1;
        self.next_batch.set(id);
        id
    }

    fn next_restored_id(&self) -> u64 {
        let id = self.next_restored.get() + 1;
        self.next_restored.set(id);
        id
    }

    fn claim(&self) {
        let Some(user) = self.firestore.user() else {
            return;
        };
        for queued in self.queue.borrow_mut().iter_mut() {
            queued.user.get_or_insert_with(|| user.clone());
        }
    }

    pub(crate) fn adopt(&self) {
        let unsent = self.firestore.take_unsent();
        self.claim();
        let user = self.firestore.user();
        let mut restored = VecDeque::new();
        for (writes, meta) in unsent {
            if self
                .queue
                .borrow()
                .iter()
                .any(|queued| queued.meta.key == meta.key)
            {
                continue;
            }
            restored.push_back(Queued {
                id: self.next_restored_id(),
                user: user.clone(),
                writes,
                meta,
                done: None,
            });
        }
        if !restored.is_empty() {
            {
                let mut queue = self.queue.borrow_mut();
                restored.append(&mut queue);
                *queue = restored;
            }
            self.mirror();
        }
        self.pump();
    }

    fn mirror(&self) {
        let user = self.firestore.user();
        let mine: Vec<(u64, Vec<JsonValue>, BatchMeta)> = self
            .queue
            .borrow()
            .iter()
            .filter(|queued| queued.user == user)
            .map(|queued| (queued.id, queued.writes.clone(), queued.meta.clone()))
            .collect();
        let batches = mine
            .iter()
            .map(|(id, writes, _)| (*id, writes.clone()))
            .collect();
        let outcome = self.engine.borrow_mut().replace_batches(batches);
        self.deliver(outcome);
        self.firestore.update_cache(|cache| {
            cache.drop_pending();
            for (id, writes, meta) in mine {
                cache.add_pending(id, writes);
                cache.set_meta(id, meta);
            }
        });
        self.firestore.save_writes();
    }

    pub(crate) fn cancel_waiters(&self) {
        let waiters = std::mem::take(&mut *self.waiters.borrow_mut());
        drop(waiters);
    }

    pub(crate) fn user_changed(&self) {
        let outcome = self.engine.borrow_mut().change_user();
        self.disconnect();
        self.deliver(outcome);
        self.adopt();
        self.mirror();
        self.reconnect();
        self.kick();
        self.pump();
    }

    fn reconnect(&self) {
        if !self.enabled.get() {
            return;
        }
        let targets: Vec<(i64, LiveTarget)> = self
            .listeners
            .borrow()
            .iter()
            .map(|(id, listening)| (*id, listening.target.clone()))
            .collect();
        if targets.is_empty() {
            return;
        }
        let channel = self.connect();
        let database_name = self.firestore.database_name();
        for (id, target) in targets {
            channel.add(id, wire_target(&database_name, &target));
        }
    }

    fn pump(&self) {
        if engine_id().is_none() || self.queue.borrow().is_empty() || self.pumping.replace(true) {
            return;
        }
        let Some(me) = self.me.upgrade() else {
            return;
        };
        // why: NSH cancels a task with its component, and a queued write outlives every component.
        Owner::detached().run(|| spawn(me.drain()));
    }

    async fn drain(self: Rc<Self>) {
        let mut delay = FIRST_DELAY_MS;
        self.firestore.settle_user().await;
        if !self.firestore.is_terminated() {
            self.adopt();
        }
        while !self.firestore.is_terminated() && self.enabled.get() {
            self.firestore.settle_user().await;
            if self.firestore.is_terminated() || !self.enabled.get() {
                break;
            }
            self.adopt();
            let user = self.firestore.user();
            let head = self
                .queue
                .borrow()
                .iter()
                .find(|queued| queued.user == user)
                .map(|queued| queued.id);
            let Some(id) = head else {
                break;
            };
            let result = self.attempt(id).await;
            if self.firestore.is_terminated() {
                break;
            }
            match result {
                Err(error) if transient(&error) => {
                    self.pause(delay).await;
                    delay = (delay * DELAY_FACTOR).min(MAX_DELAY_MS);
                }
                result => {
                    self.finish(id, result);
                    delay = FIRST_DELAY_MS;
                }
            }
        }
        self.pumping.set(false);
    }

    async fn attempt(&self, id: u64) -> Result<Option<String>, FirebaseError> {
        let found = self
            .queue
            .borrow()
            .iter()
            .find(|queued| queued.id == id)
            .map(|queued| {
                (
                    queued.writes.clone(),
                    queued.user.clone(),
                    queued.meta.clone(),
                )
            });
        let Some((writes, user, mut meta)) = found else {
            return Err(terminated());
        };
        let user = user.as_deref();
        let targets = increment_targets(&writes);
        let guarded = !targets.is_empty();
        if guarded && meta.transaction.is_none() {
            meta.transaction = Some(self.firestore.begin_transaction(user).await?);
            meta.sent = false;
            meta.baseline = match self.firestore.update_times(&targets).await {
                Ok(times) => Some(times),
                Err(error) if error.code == PERMISSION_DENIED => None,
                Err(error) => return Err(error),
            };
            self.keep(id, &meta);
        }
        let sent_before = meta.sent;
        if !sent_before && (guarded || creates(&writes)) {
            meta.sent = true;
            self.keep(id, &meta);
        }
        let committed = self
            .firestore
            .commit_as(user, writes.clone(), meta.transaction.as_deref())
            .await;
        let error = match committed {
            Ok(commit_time) => return Ok(commit_time),
            Err(error) => error,
        };
        let closed = guarded && transaction_closed(&error);
        if !closed && !(sent_before && error.code == ALREADY_EXISTS) {
            return Err(error);
        }
        if sent_before {
            let landed = match &meta.baseline {
                _ if !guarded => true,
                Some(before) => {
                    let now = self.firestore.update_times(&targets).await?;
                    applied(&targets, before, &now)
                }
                None => false,
            };
            if landed {
                return Ok(None);
            }
        }
        meta.transaction = None;
        meta.sent = false;
        meta.baseline = None;
        self.keep(id, &meta);
        Err(FirebaseError::new(UNAVAILABLE, "the write is sent again"))
    }

    fn keep(&self, id: u64, meta: &BatchMeta) {
        if let Some(queued) = self.queue.borrow_mut().iter_mut().find(|q| q.id == id) {
            queued.meta = meta.clone();
        }
        self.firestore
            .with_cache(|cache| cache.set_meta(id, meta.clone()));
        self.firestore.save_writes();
    }

    fn finish(&self, id: u64, result: Result<Option<String>, FirebaseError>) {
        let queued = {
            let mut queue = self.queue.borrow_mut();
            let index = queue.iter().position(|queued| queued.id == id);
            index.and_then(|index| queue.remove(index))
        };
        let Some(queued) = queued else {
            return;
        };
        if queued.user == self.firestore.user() {
            let outcome = match &result {
                Ok(commit_time) => self
                    .engine
                    .borrow_mut()
                    .acknowledge(id, commit_time.as_deref()),
                Err(_) => self.engine.borrow_mut().reject(id),
            };
            self.deliver(outcome);
            self.firestore.update_cache(|cache| {
                cache.remove_pending(id);
                if let Ok(commit_time) = &result {
                    cache.acknowledge(&queued.writes, commit_time.as_deref());
                }
            });
            self.firestore.save_writes();
        } else if let Some(user) = &queued.user {
            self.firestore.forget_unsent(user, &queued.meta.key);
        }
        match queued.done {
            Some(done) => {
                let _ = done.send(result.map(|_| ()));
            }
            None => {
                if let Err(error) = result {
                    log(LogLevel::Warn, "firestore", &error.to_string());
                }
            }
        }
        self.settle(id);
    }

    async fn pause(&self, delay_ms: f64) {
        let (kick, kicked) = oneshot::channel();
        self.kick.replace(Some(kick));
        let mut jitter = [0];
        random_bytes(&mut jitter);
        let factor = 0.5 + f64::from(jitter[0]) / 255.0;
        first_of(
            kicked,
            timer(Duration::from_millis((delay_ms * factor) as u64)),
        )
        .await;
    }

    fn kick(&self) {
        if let Some(kick) = self.kick.borrow_mut().take() {
            let _ = kick.send(());
        }
    }

    fn reached(&self) {
        let outcome = self.engine.borrow_mut().set_unreachable(false);
        if let Some(outcome) = outcome {
            self.deliver(outcome);
            self.kick();
        }
    }

    fn unreachable(&self) {
        let outcome = self.engine.borrow_mut().set_unreachable(true);
        if let Some(outcome) = outcome {
            self.deliver(outcome);
        }
    }

    fn settle(&self, id: u64) {
        let waiters = std::mem::take(&mut *self.waiters.borrow_mut());
        let mut kept = Vec::new();
        for (mut ids, done) in waiters {
            ids.remove(&id);
            if ids.is_empty() {
                let _ = done.send(());
            } else {
                kept.push((ids, done));
            }
        }
        self.waiters.borrow_mut().extend(kept);
    }

    fn pending_ids(&self) -> BTreeSet<u64> {
        let user = self.firestore.user();
        self.queue
            .borrow()
            .iter()
            .filter(|queued| queued.user == user || queued.user.is_none())
            .map(|queued| queued.id)
            .collect()
    }

    pub(crate) async fn wait_for_pending_writes(&self) -> Result<(), FirebaseError> {
        self.firestore.assert_running()?;
        if engine_id().is_some() {
            self.firestore.settle_user().await;
            self.firestore.assert_running()?;
            self.adopt();
        }
        let ids = self.pending_ids();
        if ids.is_empty() {
            return Ok(());
        }
        let (done, finished) = oneshot::channel();
        self.waiters.borrow_mut().push((ids, done));
        finished.await.map_err(|_| {
            FirebaseError::new(CANCELLED, "the user changed or the instance was terminated")
        })
    }

    pub(crate) fn enable_network(&self) -> Result<(), FirebaseError> {
        self.firestore.assert_running()?;
        if self.enabled.replace(true) {
            return Ok(());
        }
        let outcome = self.engine.borrow_mut().set_online(true);
        self.deliver(outcome);
        for resume in self.held.take() {
            let _ = resume.send(());
        }
        self.reconnect();
        self.kick();
        self.pump();
        Ok(())
    }

    pub(crate) fn disable_network(&self) -> Result<(), FirebaseError> {
        self.firestore.assert_running()?;
        if !self.enabled.replace(false) {
            return Ok(());
        }
        self.disconnect();
        let outcome = self.engine.borrow_mut().set_online(false);
        self.deliver(outcome);
        self.kick();
        Ok(())
    }

    pub(crate) fn terminate(&self) {
        self.disconnect();
        let listeners = std::mem::take(&mut *self.listeners.borrow_mut());
        drop(listeners);
        self.in_sync.borrow_mut().clear();
        self.waiters.borrow_mut().clear();
        self.held.borrow_mut().clear();
        let queue = std::mem::take(&mut *self.queue.borrow_mut());
        for done in queue.into_iter().filter_map(|queued| queued.done) {
            let _ = done.send(Err(terminated()));
        }
        self.kick();
    }

    pub(crate) fn stats(&self) -> ListenStats {
        let sizes = self.engine.borrow().sizes();
        ListenStats {
            listeners: self.listeners.borrow().len(),
            targets: sizes.targets,
            documents: sizes.documents,
            pending_writes: self.pending_ids().len(),
            connected: self.channel.borrow().is_some(),
        }
    }

    fn stop(&self, id: i64) {
        if self.listeners.borrow_mut().remove(&id).is_none() {
            return;
        }
        self.engine.borrow_mut().unlisten(id);
        if let Some(channel) = self.current_channel() {
            channel.remove(id);
        }
        if self.listeners.borrow().is_empty() {
            self.disconnect();
        }
    }

    fn current_channel(&self) -> Option<Rc<ListenChannel>> {
        self.channel.borrow().clone()
    }

    fn connect(&self) -> Rc<ListenChannel> {
        if let Some(channel) = self.current_channel() {
            return channel;
        }
        let handler = Box::new(Handler(self.me.clone()));
        let channel = ListenChannel::open(self.firestore.clone(), handler);
        *self.channel.borrow_mut() = Some(Rc::clone(&channel));
        channel
    }

    fn disconnect(&self) {
        let channel = self.channel.borrow_mut().take();
        if let Some(channel) = channel {
            channel.close();
        }
    }

    fn remember(&self, target: &LiveTarget, raised: &Raised) {
        if raised.from_cache {
            return;
        }
        self.firestore.update_cache(|cache| {
            for view in raised.docs.iter().filter(|view| !view.pending) {
                cache.remember(&view.doc.path, Some(view.doc.clone()));
            }
            if let LiveTarget::Document(path) = target
                && raised.docs.is_empty()
                && !raised.has_pending_writes
            {
                cache.remember(path, None);
            }
        });
    }

    fn deliver(&self, outcome: Outcome) {
        let raised_any = !outcome.raised.is_empty();
        for raised in outcome.raised {
            let found = self
                .listeners
                .borrow()
                .get(&raised.id)
                .map(|listening| (Rc::clone(&listening.next), listening.target.clone()));
            if let Some((next, target)) = found {
                self.remember(&target, &raised);
                next(raised);
            }
        }
        let failed = !outcome.errors.is_empty();
        for failure in outcome.errors {
            let listening = self.listeners.borrow_mut().remove(&failure.id);
            if let Some(channel) = self.current_channel() {
                channel.forget(failure.id);
            }
            if let Some(listening) = listening {
                (listening.error)(FirebaseError::new(&failure.code, failure.message));
            }
        }
        if failed && self.listeners.borrow().is_empty() {
            self.disconnect();
        }
        for id in outcome.relisten {
            if let Some(channel) = self.current_channel() {
                channel.relisten(id);
            }
        }
        if raised_any {
            let callbacks: Vec<Rc<dyn Fn()>> = self
                .in_sync
                .borrow()
                .iter()
                .map(|(_, callback)| Rc::clone(callback))
                .collect();
            for callback in callbacks {
                callback();
            }
        }
    }
}

fn terminated() -> FirebaseError {
    FirebaseError::new(CANCELLED, "the Firestore instance was terminated")
}

async fn first_of(kicked: oneshot::Receiver<()>, sleep: impl Future<Output = ()>) {
    let mut kicked = kicked;
    let mut sleep = pin!(sleep);
    std::future::poll_fn(|cx| {
        if Pin::new(&mut kicked).poll(cx).is_ready() {
            return Poll::Ready(());
        }
        sleep.as_mut().poll(cx)
    })
    .await;
}
