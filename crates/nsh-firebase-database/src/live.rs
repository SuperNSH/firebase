use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use nsh_core::element::engine_id;
use nsh_firebase_core::{Subscription, lock};
use serde_json::Value as JsonValue;

use crate::database::DatabaseReference;
use crate::engine::{EngineListener, EventType};
use crate::link::detached;
use crate::listener::{
    ListenHandle, ListenStatus, Listener, ReconnectClock, ReconnectPolicy, start_listen,
};
use crate::node::Path;
use crate::query::QueryParams;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static HELD: RefCell<HashMap<u64, Vec<Subscription>>> = RefCell::default();
}

fn hold(id: u64, subscription: Subscription) {
    HELD.with_borrow_mut(|held| held.entry(id).or_default().push(subscription));
}

struct Subscriber {
    id: u64,
    reference: DatabaseReference,
    clock: Arc<dyn ReconnectClock>,
    listener: Listener,
    over: AtomicBool,
    signed_in: AtomicBool,
    stream: Mutex<Option<ListenHandle>>,
}

pub(crate) fn start_subscriber(
    reference: DatabaseReference,
    clock: Arc<dyn ReconnectClock>,
    listener: Listener,
) -> ListenHandle {
    let subscriber = Arc::new(Subscriber {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        reference,
        clock,
        listener,
        over: AtomicBool::new(false),
        signed_in: AtomicBool::new(false),
        stream: Mutex::new(None),
    });
    if engine_id().is_none() {
        subscriber.stream();
    } else {
        subscriber.follow();
    }
    ListenHandle::new(move || subscriber.off())
}

impl Subscriber {
    fn follow(self: &Arc<Self>) {
        let watching = Arc::clone(self);
        let app = self.reference.db.app();
        let subscription = app.on_auth_token_changed(move |token| {
            if token.is_some() {
                watching.go_live();
            }
        });
        hold(self.id, subscription);
        let subscriber = Arc::clone(self);
        detached(async move {
            if subscriber.reference.db.signed_in().await.unwrap_or(false) {
                subscriber.go_live();
            } else {
                subscriber.stream();
            }
        });
    }

    fn is_over(&self) -> bool {
        self.over.load(Ordering::SeqCst)
    }

    fn off(&self) {
        self.over.store(true, Ordering::SeqCst);
        self.end_stream();
        let held = HELD.try_with(|held| held.borrow_mut().remove(&self.id));
        drop(held);
    }

    fn end_stream(&self) {
        let stream = lock(&self.stream).take();
        if let Some(stream) = stream {
            stream.off();
        }
    }

    fn stream(&self) {
        if self.is_over() || self.signed_in.load(Ordering::SeqCst) {
            return;
        }
        let params = self.reference.query.encode().unwrap_or_default();
        let reference = self.reference.clone();
        let stream = start_listen(
            move || reference.stream_request(&params),
            self.reference.streams(),
            Arc::clone(&self.clock),
            ReconnectPolicy::default(),
            Arc::clone(&self.listener),
        );
        *lock(&self.stream) = Some(stream);
        if self.is_over() || self.signed_in.load(Ordering::SeqCst) {
            self.end_stream();
        }
    }

    fn go_live(self: &Arc<Self>) {
        if self.is_over() || self.signed_in.swap(true, Ordering::SeqCst) {
            return;
        }
        self.end_stream();
        let Ok(link) = self.reference.db.link() else {
            (self.listener)(None, ListenStatus::Revoked);
            return;
        };
        let reported = Rc::new(Reported {
            subscriber: Arc::clone(self),
            value: RefCell::new(None),
            status: RefCell::new(ListenStatus::Connecting),
        });
        let (connection, data, cancelled) = (
            Rc::clone(&reported),
            Rc::clone(&reported),
            Rc::clone(&reported),
        );
        let connection = EngineListener::new(
            EventType::Value,
            move |event| connection.connected(*event.node.leaf() == JsonValue::Bool(true)),
            |_| {},
        );
        let data = EngineListener::new(
            EventType::Value,
            move |event| {
                let value = data.subscriber.reference.ordered(&event.node);
                data.value.replace(value);
                data.report();
            },
            move |_| cancelled.revoked(),
        );
        let connected: Path = vec![".info".to_owned(), "connected".to_owned()];
        let (path, query) = (self.reference.segments(), self.reference.query.clone());
        reported.report();
        link.act(|engine| {
            engine.add_listener(&connected, &QueryParams::default(), &connection);
            engine.add_listener(&path, &query, &data);
        });
        hold(
            self.id,
            Subscription::new(move || {
                link.release(move |engine| {
                    engine.remove_listener(&connected, &QueryParams::default(), &connection);
                    engine.remove_listener(&path, &query, &data);
                });
            }),
        );
    }
}

struct Reported {
    subscriber: Arc<Subscriber>,
    value: RefCell<Option<JsonValue>>,
    status: RefCell<ListenStatus>,
}

impl Reported {
    fn connected(&self, connected: bool) {
        if connected {
            self.status.replace(ListenStatus::Live);
        } else if *self.status.borrow() == ListenStatus::Live {
            self.status
                .replace(ListenStatus::Reconnecting { attempt: 1 });
        } else {
            return;
        }
        self.report();
    }

    fn revoked(&self) {
        self.status.replace(ListenStatus::Revoked);
        self.report();
        self.subscriber.off();
    }

    fn report(&self) {
        if self.subscriber.is_over() {
            return;
        }
        let value = self.value.borrow().clone();
        let status = *self.status.borrow();
        (self.subscriber.listener)(value.as_ref(), status);
    }
}
