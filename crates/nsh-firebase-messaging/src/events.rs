use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    future::Future,
    rc::Rc,
    sync::{Arc, Weak},
};

use nsh_core::prelude::{spawn, try_os};
use nsh_firebase_core::{
    Subscription,
    bus::{EventBus, ListenerId},
    error::FirebaseError,
    host::HostListener,
    logging::{LogLevel, log},
    wire_gen::{MessagingBackgroundDone, MessagingBackgroundDoneArgs, events},
};
use serde_json::{Map, Value as JsonValue};

use crate::{
    messaging::Messaging,
    types::{
        BackgroundResult, BackgroundWork, Event, RemoteMessage, SendErrorEvent, unavailable_error,
    },
};

const EVENTS: [&str; 10] = [
    events::MESSAGING_MESSAGE,
    events::MESSAGING_PRESS,
    events::MESSAGING_TOKEN_REFRESHED,
    events::MESSAGING_BACKGROUND_MESSAGE,
    events::MESSAGING_DELETED_MESSAGES,
    events::MESSAGING_MESSAGE_SENT,
    events::MESSAGING_SEND_ERROR,
    events::MESSAGING_REGISTERED,
    events::MESSAGING_UNREGISTERED,
    events::MESSAGING_OPEN_SETTINGS,
];

struct Listening {
    owner: Weak<EventBus>,
    event: &'static str,
    listener: HostListener,
}

struct Untyped {
    owner: Weak<EventBus>,
    id: ListenerId,
    _native: Subscription,
}

type SettingsHandler = Rc<dyn Fn(Option<RemoteMessage>)>;

#[derive(Default)]
struct Settings {
    watching: Option<Subscription>,
    opened: bool,
    handler: Option<SettingsHandler>,
    waiting: Option<Option<RemoteMessage>>,
}

thread_local! {
    static LISTENING: RefCell<BTreeMap<u64, Listening>> = const { RefCell::new(BTreeMap::new()) };
    static NEXT_LISTENING: Cell<u64> = const { Cell::new(0) };
    static UNTYPED: RefCell<Vec<Untyped>> = const { RefCell::new(Vec::new()) };
    static BACKGROUND: RefCell<Option<Subscription>> = const { RefCell::new(None) };
    static REGISTERED_ID: RefCell<Option<String>> = const { RefCell::new(None) };
    static ENDED_ID: RefCell<Option<String>> = const { RefCell::new(None) };
    static REGISTRATION: RefCell<Vec<Subscription>> = const { RefCell::new(Vec::new()) };
    static SETTINGS: RefCell<Settings> = RefCell::default();
}

fn soon(work: impl FnOnce() + 'static) {
    if try_os().is_some() {
        spawn(async move { work() });
    } else {
        work();
    }
}

fn text_of(value: &JsonValue) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

pub(crate) fn read_message(payload: &JsonValue) -> Option<RemoteMessage> {
    let message = decode_message(payload);
    if message.is_none() {
        log(
            LogLevel::Warn,
            "firebase",
            "a message arrived in another shape",
        );
    }
    message
}

fn decode_message(payload: &JsonValue) -> Option<RemoteMessage> {
    let mut fields = payload.as_object()?.clone();
    let data: Map<String, JsonValue> = fields
        .get("data")
        .and_then(JsonValue::as_object)
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.clone(), JsonValue::String(text_of(value))))
        .collect();
    fields.insert("data".to_owned(), JsonValue::Object(data));
    serde_json::from_value(JsonValue::Object(fields)).ok()
}

fn optional_message(payload: &JsonValue) -> Option<RemoteMessage> {
    payload
        .get("message")
        .filter(|message| !message.is_null())
        .and_then(read_message)
}

fn token_of(payload: &JsonValue) -> Option<String> {
    payload["token"]
        .as_str()
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
}

fn is_heard(event: Event, payload: &JsonValue) -> bool {
    !matches!(event, Event::Token) || token_of(payload).is_some()
}

fn open_settings(payload: &JsonValue) {
    let message = optional_message(payload);
    let handler = SETTINGS.with_borrow_mut(|settings| {
        settings.opened = true;
        if settings.handler.is_none() {
            settings.waiting = Some(message.clone());
        }
        settings.handler.clone()
    });
    if let Some(handler) = handler {
        handler(message);
    }
}

impl Messaging {
    pub fn on(
        &self,
        event: Event,
        listener: impl Fn(&JsonValue) + Send + Sync + 'static,
    ) -> Result<ListenerId, FirebaseError> {
        let listener = Arc::new(listener);
        let dispatched = Arc::clone(&listener);
        let id = self
            .events
            .on(event.name(), move |payload| dispatched(payload));
        let owner = Arc::downgrade(&self.events);
        let alive = Weak::clone(&owner);
        let native = self.host.on(
            event.host_event(),
            Rc::new(move |payload| {
                if alive.strong_count() > 0 && is_heard(event, payload) {
                    listener(payload);
                }
            }),
        );
        UNTYPED.with_borrow_mut(|all| {
            all.push(Untyped {
                owner,
                id,
                _native: native,
            });
        });
        Ok(id)
    }

    pub fn off(&self, id: ListenerId) {
        self.events.off(id);
        let owner = Arc::downgrade(&self.events);
        let removed = UNTYPED.with_borrow_mut(|all| {
            let index = all
                .iter()
                .position(|known| known.id == id && known.owner.ptr_eq(&owner))?;
            Some(all.swap_remove(index))
        });
        drop(removed);
    }

    pub fn dispatch(&self, event: &str, payload: &JsonValue) -> bool {
        if !EVENTS.contains(&event) {
            return false;
        }
        if let Some(event) = Event::from_host_event(event)
            && is_heard(event, payload)
        {
            self.events.emit(event.name(), payload);
        }
        let owner = Arc::downgrade(&self.events);
        let listeners: Vec<HostListener> = LISTENING.with_borrow(|all| {
            all.values()
                .filter(|known| known.event == event && known.owner.ptr_eq(&owner))
                .map(|known| Rc::clone(&known.listener))
                .collect()
        });
        for listener in listeners {
            listener(payload);
        }
        true
    }

    fn listen(&self, event: &'static str, listener: impl Fn(&JsonValue) + 'static) -> Subscription {
        let listener: HostListener = Rc::new(listener);
        let native = self.host.on(event, Rc::clone(&listener));
        let id = NEXT_LISTENING.get();
        NEXT_LISTENING.set(id + 1);
        let listening = Listening {
            owner: Arc::downgrade(&self.events),
            event,
            listener,
        };
        LISTENING.with_borrow_mut(|all| all.insert(id, listening));
        Subscription::new(move || {
            drop(native);
            let removed = LISTENING.try_with(|all| all.borrow_mut().remove(&id));
            drop(removed);
        })
    }

    pub fn on_message(&self, listener: impl Fn(RemoteMessage) + 'static) -> Subscription {
        self.listen(events::MESSAGING_MESSAGE, move |payload| {
            if let Some(message) = read_message(payload) {
                listener(message);
            }
        })
    }

    pub fn on_notification_opened_app(
        &self,
        listener: impl Fn(RemoteMessage) + 'static,
    ) -> Subscription {
        self.listen(events::MESSAGING_PRESS, move |payload| {
            if let Some(message) = optional_message(payload) {
                listener(message);
            }
        })
    }

    pub fn on_token_refresh(&self, listener: impl Fn(String) + 'static) -> Subscription {
        self.listen(events::MESSAGING_TOKEN_REFRESHED, move |payload| {
            if let Some(token) = token_of(payload) {
                listener(token);
            }
        })
    }

    pub fn on_deleted_messages(&self, listener: impl Fn() + 'static) -> Subscription {
        self.listen(events::MESSAGING_DELETED_MESSAGES, move |_| listener())
    }

    pub fn on_message_sent(&self, listener: impl Fn(String) + 'static) -> Subscription {
        self.listen(events::MESSAGING_MESSAGE_SENT, move |payload| {
            if let Some(id) = payload["messageId"].as_str() {
                listener(id.to_owned());
            }
        })
    }

    pub fn on_send_error(&self, listener: impl Fn(SendErrorEvent) + 'static) -> Subscription {
        self.listen(events::MESSAGING_SEND_ERROR, move |payload| {
            if let (Some(id), Some(code)) =
                (payload["messageId"].as_str(), payload["code"].as_str())
            {
                listener(SendErrorEvent {
                    message_id: id.to_owned(),
                    error: FirebaseError::new(code, "the message was not sent"),
                });
            }
        })
    }

    fn watch_registration(&self) {
        if REGISTRATION.with_borrow(|watching| !watching.is_empty()) {
            return;
        }
        let registered = self.listen(events::MESSAGING_REGISTERED, |payload| {
            REGISTERED_ID.set(token_of(payload));
        });
        let unregistered = self.listen(events::MESSAGING_UNREGISTERED, |_| {
            ENDED_ID.set(REGISTERED_ID.take());
        });
        REGISTRATION.set(vec![registered, unregistered]);
    }

    pub fn on_registered(&self, listener: impl Fn(Option<String>) + 'static) -> Subscription {
        self.watch_registration();
        let known = REGISTERED_ID.with_borrow(Clone::clone);
        let listener = Rc::new(listener);
        let live = Rc::clone(&listener);
        let native = self.listen(events::MESSAGING_REGISTERED, move |payload| {
            live(token_of(payload));
        });
        let alive = Rc::downgrade(&listener);
        if known.is_some() {
            soon(move || {
                if let Some(listener) = alive.upgrade() {
                    listener(known);
                }
            });
        }
        Subscription::new(move || drop((native, listener)))
    }

    pub fn on_unregistered(&self, listener: impl Fn(Option<String>) + 'static) -> Subscription {
        self.watch_registration();
        self.listen(events::MESSAGING_UNREGISTERED, move |_| {
            listener(ENDED_ID.with_borrow(Clone::clone));
        })
    }

    pub fn set_background_message_handler<F>(&self, handler: impl Fn(RemoteMessage) -> F + 'static)
    where
        F: Future<Output = BackgroundResult> + 'static,
    {
        BACKGROUND.take();
        let messaging = self.clone();
        let subscription = self.listen(events::MESSAGING_BACKGROUND_MESSAGE, move |payload| {
            let Some(id) = payload["id"].as_str() else {
                return;
            };
            let work: BackgroundWork = match read_message(&payload["message"]) {
                Some(message) => Box::pin(handler(message)),
                None => Box::pin(std::future::ready(BackgroundResult::Failed)),
            };
            messaging.run_in_background(id.to_owned(), work);
        });
        BACKGROUND.set(Some(subscription));
    }

    fn run_in_background(&self, id: String, work: BackgroundWork) {
        if try_os().is_none() {
            log(
                LogLevel::Warn,
                "firebase",
                "a background message arrived with no app running",
            );
            return;
        }
        let messaging = self.clone();
        spawn(async move {
            let args = MessagingBackgroundDoneArgs {
                id,
                result: work.await.as_str().to_owned(),
            };
            if let Err(error) = messaging.call::<MessagingBackgroundDone>(&args).await {
                let message = format!("the background message was not ended: {}", error.code);
                log(LogLevel::Warn, "firebase", &message);
            }
        });
    }

    fn watch_settings(&self) {
        if SETTINGS.with_borrow(|settings| settings.watching.is_some()) {
            return;
        }
        let watching = self.listen(events::MESSAGING_OPEN_SETTINGS, open_settings);
        SETTINGS.with_borrow_mut(|settings| settings.watching = Some(watching));
    }

    pub fn set_open_settings_for_notifications_handler(
        &self,
        handler: impl Fn(Option<RemoteMessage>) + 'static,
    ) {
        let handler: SettingsHandler = Rc::new(handler);
        let waiting = SETTINGS.with_borrow_mut(|settings| {
            settings.handler = Some(Rc::clone(&handler));
            settings.waiting.take()
        });
        self.watch_settings();
        if let Some(message) = waiting {
            soon(move || handler(message));
        }
    }

    pub async fn get_did_open_settings_for_notification(&self) -> Result<bool, FirebaseError> {
        self.watch_settings();
        self.permission().await?;
        Ok(SETTINGS.with_borrow_mut(|settings| std::mem::take(&mut settings.opened)))
    }

    pub async fn send_message(&self, _message: &RemoteMessage) -> Result<(), FirebaseError> {
        Err(FirebaseError {
            message:
                "Google shut down messages sent from an app to FCM, so send_message has no service"
                    .to_owned(),
            ..unavailable_error()
        })
    }
}
