#[path = "support/listening.rs"]
mod listening;
#[path = "support/vectors.rs"]
mod vectors;

use std::{cell::RefCell, rc::Rc, sync::Arc};

use listening::{Listening, emit, payloads};
use nsh_firebase_core::PureHost;
use nsh_firebase_messaging::{
    ApnsTokenType, AuthorizationStatus, BackgroundResult, Event, ForegroundPresentationOptions,
    IosPermissions, MessageNotification, MessagePriority, Messaging, NotificationAndroidPriority,
    NotificationAndroidVisibility, NotificationChannel, Permission, RemoteMessage, TokenOptions,
};
use serde_json::{Value, json};
use vectors::{Fake, check_call, vector};

const PRODUCT: &str = "messaging";

fn messaging_answering(reply: usize) -> (Messaging, Arc<Fake>) {
    let fake = Fake::new(PRODUCT, reply);
    (Messaging::new(Arc::new(Listening(fake.clone()))), fake)
}

fn messaging() -> (Messaging, Arc<Fake>) {
    messaging_answering(0)
}

#[derive(Clone, Default)]
struct Heard(Rc<RefCell<Vec<Value>>>);

impl Heard {
    fn push(&self, value: Value) {
        self.0.borrow_mut().push(value);
    }

    fn all(&self) -> Vec<Value> {
        self.0.borrow().clone()
    }
}

fn as_json(message: &RemoteMessage) -> Value {
    serde_json::to_value(message).unwrap()
}

fn every_permission() -> IosPermissions {
    serde_json::from_value(vector("firebase.messaging.requestPermission")["args"][0].clone())
        .unwrap()
}

fn sender() -> TokenOptions {
    TokenOptions {
        sender_id: Some("senderId".to_owned()),
    }
}

#[tokio::test]
async fn every_call_emits_its_vector_and_maps_its_error() {
    let (m, fake) = messaging();
    let channel = NotificationChannel {
        description: Some("description".to_owned()),
        ..NotificationChannel::new("id-1", "sample")
    };
    let notification = MessageNotification::new("id-1", "Title", "Body").silent(true);
    let shown = ForegroundPresentationOptions {
        alert: true,
        badge: true,
        sound: true,
    };
    check_call!(
        fake,
        "firebase.messaging.createChannel",
        m.create_channel(&channel)
    );
    check_call!(fake, "firebase.messaging.token", m.token_with(sender()));
    check_call!(
        fake,
        "firebase.messaging.deleteToken",
        m.delete_token(sender())
    );
    check_call!(
        fake,
        "firebase.messaging.permission",
        m.get_notification_settings()
    );
    check_call!(
        fake,
        "firebase.messaging.requestPermission",
        m.request_notification_settings(&every_permission())
    );
    check_call!(
        fake,
        "firebase.messaging.registerForRemoteMessages",
        m.register_device_for_remote_messages()
    );
    check_call!(
        fake,
        "firebase.messaging.unregisterForRemoteMessages",
        m.unregister_device_for_remote_messages()
    );
    check_call!(
        fake,
        "firebase.messaging.isRegisteredForRemoteMessages",
        m.is_device_registered_for_remote_messages()
    );
    check_call!(fake, "firebase.messaging.getAPNSToken", m.get_apns_token());
    check_call!(
        fake,
        "firebase.messaging.setAPNSToken",
        json!({ "token": "0aFF", "type": "prod" }),
        m.set_apns_token("0aFF", ApnsTokenType::Prod)
    );
    check_call!(
        fake,
        "firebase.messaging.initialMessage",
        m.get_initial_notification()
    );
    check_call!(
        fake,
        "firebase.messaging.setForegroundPresentation",
        m.set_foreground_notification_presentation_options(shown)
    );
    check_call!(fake, "firebase.messaging.subscribe", m.subscribe("news"));
    check_call!(
        fake,
        "firebase.messaging.unsubscribe",
        m.unsubscribe("news")
    );
    check_call!(
        fake,
        "firebase.messaging.isAutoInitEnabled",
        m.is_auto_init_enabled()
    );
    check_call!(
        fake,
        "firebase.messaging.setAutoInitEnabled",
        m.set_auto_init_enabled(true)
    );
    check_call!(fake, "firebase.messaging.register", m.register());
    check_call!(fake, "firebase.messaging.unregister", m.unregister());
    check_call!(
        fake,
        "firebase.messaging.setDeliveryMetricsExport",
        m.set_delivery_metrics_export_to_big_query(true)
    );
    check_call!(
        fake,
        "firebase.messaging.isDeliveryMetricsExport",
        m.is_delivery_metrics_export_to_big_query_enabled()
    );
    check_call!(
        fake,
        "firebase.messaging.setNotificationDelegation",
        m.set_notification_delegation_enabled(true)
    );
    check_call!(
        fake,
        "firebase.messaging.isNotificationDelegation",
        m.is_notification_delegation_enabled()
    );
    check_call!(fake, "firebase.messaging.show", m.show(&notification));
    check_call!(fake, "firebase.messaging.close", m.close("id-1"));
    check_call!(fake, "firebase.messaging.setBadge", m.set_badge(3));
    assert_eq!(fake.missing(), ["firebase.messaging.backgroundDone"]);
}

#[tokio::test]
async fn replies_come_back_typed() {
    let (m, _fake) = messaging();
    let settings = m.get_notification_settings().await.unwrap();
    assert_eq!(
        settings.authorization_status,
        AuthorizationStatus::NotDetermined
    );
    assert_eq!(settings.settings["sample"], "sample");
    let expected = &vector("firebase.messaging.initialMessage")["replies"][0]["message"];
    let message = m.get_initial_notification().await.unwrap().unwrap();
    assert_eq!(as_json(&message), *expected);
    let (m, _fake) = messaging_answering(1);
    assert!(m.get_initial_notification().await.unwrap().is_none());
    assert_eq!(m.get_apns_token().await.unwrap(), None);
    assert_eq!(
        m.has_permission().await.unwrap(),
        AuthorizationStatus::NotDetermined
    );
    assert_eq!(m.permission().await.unwrap(), Permission::Default);
    assert!(m.is_supported().await);
    assert!(!m.get_is_headless().await);
}

#[tokio::test]
async fn what_is_left_out_stays_out() {
    let (m, fake) = messaging();
    m.token().await.unwrap();
    m.request_permission().await.unwrap();
    m.create_channel(&NotificationChannel::new("i", "n"))
        .await
        .unwrap();
    let args: Vec<Value> = fake.calls().into_iter().map(|(_, args)| args).collect();
    assert_eq!(
        args,
        [
            json!({}),
            json!({}),
            json!({ "id": "i", "name": "n", "importance": 3 })
        ]
    );
}

#[tokio::test]
async fn wrong_arguments_are_refused_before_the_native_call() {
    let (m, fake) = messaging();
    let code = |result: Result<(), nsh_firebase_core::FirebaseError>| result.unwrap_err().code;
    assert_eq!(code(m.subscribe("").await), "core/invalid-argument");
    assert_eq!(code(m.subscribe("a/b").await), "messaging/invalid-topic");
    let long = "x".repeat(901);
    assert_eq!(code(m.unsubscribe(&long).await), "messaging/invalid-topic");
    for token in ["", "xyz", "abc"] {
        assert_eq!(
            code(m.set_apns_token(token, ApnsTokenType::default()).await),
            "core/invalid-argument"
        );
    }
    let mut channel = NotificationChannel::new("", "n");
    assert_eq!(
        code(m.create_channel(&channel).await),
        "core/invalid-argument"
    );
    channel = NotificationChannel::new("i", "n");
    channel.importance = 9;
    assert_eq!(
        code(m.create_channel(&channel).await),
        "core/invalid-argument"
    );
    assert_eq!(
        code(m.send_message(&RemoteMessage::default()).await),
        "core/unavailable"
    );
    assert!(fake.calls().is_empty());
    m.subscribe("a-Z_0.~%").await.unwrap();
}

#[test]
fn messages_and_presses_reach_their_listeners_until_they_stop() {
    let (m, _fake) = messaging();
    let (messages, opened) = (Heard::default(), Heard::default());
    let sink = messages.clone();
    let on_message = m.on_message(move |message| sink.push(as_json(&message)));
    let sink = opened.clone();
    let on_opened = m.on_notification_opened_app(move |message| sink.push(as_json(&message)));
    let sent = payloads(PRODUCT, "message");
    for payload in &sent {
        emit("firebase.messaging.message", payload.clone());
    }
    for payload in payloads(PRODUCT, "press") {
        emit("firebase.messaging.press", payload);
    }
    drop((on_message, on_opened));
    emit("firebase.messaging.message", sent[0].clone());
    assert_eq!(messages.all(), sent);
    assert_eq!(
        opened.all(),
        [payloads(PRODUCT, "press")[0]["message"].clone()]
    );
}

#[test]
fn a_message_always_has_text_data_and_a_notification_or_null() {
    let (m, _fake) = messaging();
    let heard = Heard::default();
    let sink = heard.clone();
    let _listening = m.on_message(move |message| sink.push(as_json(&message)));
    emit(
        "firebase.messaging.message",
        json!({ "data": { "n": 5, "deep": { "a": 1 }, "text": "t" } }),
    );
    emit("firebase.messaging.message", json!("not a message"));
    assert_eq!(
        heard.all(),
        [json!({ "data": { "n": "5", "deep": "{\"a\":1}", "text": "t" }, "notification": null })]
    );
}

#[test]
fn the_other_events_reach_their_listeners() {
    let (m, _fake) = messaging();
    let heard = Heard::default();
    let sinks: Vec<Heard> = vec![heard.clone(); 4];
    let mut sinks = sinks.into_iter();
    let mut sink = || sinks.next().unwrap();
    let (tokens, deleted, sent, errors) = (sink(), sink(), sink(), sink());
    let _listening = [
        m.on_token_refresh(move |token| tokens.push(json!(token))),
        m.on_deleted_messages(move || deleted.push(json!("deleted"))),
        m.on_message_sent(move |id| sent.push(json!(id))),
        m.on_send_error(move |event| errors.push(json!([event.message_id, event.error.code]))),
    ];
    emit("firebase.messaging.tokenRefreshed", json!({ "token": "" }));
    for event in [
        "tokenRefreshed",
        "deletedMessages",
        "messageSent",
        "sendError",
    ] {
        for payload in payloads(PRODUCT, event) {
            emit(&format!("firebase.messaging.{event}"), payload);
        }
    }
    assert_eq!(
        heard.all(),
        [
            json!("fake-token"),
            json!("deleted"),
            json!("messageId"),
            json!(["messageId", "messaging/unknown"])
        ]
    );
}

#[test]
fn a_late_listener_hears_the_current_registration_and_none_after_it_ended() {
    let (m, _fake) = messaging();
    let heard = Heard::default();
    let (gone, first, late, after) = (heard.clone(), heard.clone(), heard.clone(), heard.clone());
    let _gone = m.on_unregistered(move |id| gone.push(json!(["gone", id])));
    let _first = m.on_registered(move |id| first.push(json!(["first", id])));
    emit(
        "firebase.messaging.registered",
        json!({ "token": "fake-token" }),
    );
    drop(m.on_registered(move |id| late.push(json!(["late", id]))));
    emit("firebase.messaging.unregistered", json!({}));
    let _after = m.on_registered(move |id| after.push(json!(["after", id])));
    assert_eq!(
        heard.all(),
        [
            json!(["first", "fake-token"]),
            json!(["late", "fake-token"]),
            json!(["gone", "fake-token"])
        ]
    );
}

#[tokio::test]
async fn opening_the_notification_settings_is_told_once_and_reaches_the_handler() {
    let (m, _fake) = messaging();
    emit("firebase.messaging.openSettings", json!({}));
    assert!(m.get_did_open_settings_for_notification().await.unwrap());
    assert!(!m.get_did_open_settings_for_notification().await.unwrap());
    let heard = Heard::default();
    let sink = heard.clone();
    m.set_open_settings_for_notifications_handler(move |message| {
        sink.push(json!(message.and_then(|message| message.message_id)));
    });
    emit(
        "firebase.messaging.openSettings",
        json!({ "message": { "messageId": "m", "data": {}, "notification": null } }),
    );
    assert_eq!(heard.all(), [json!(null), json!("m")]);
}

#[test]
fn native_events_reach_the_untyped_listeners_until_they_are_off() {
    let (m, _fake) = messaging();
    let (send, receive) = std::sync::mpsc::channel();
    let id = m
        .on(Event::Token, move |payload| {
            send.send(payload.clone()).unwrap();
        })
        .unwrap();
    emit("firebase.messaging.tokenRefreshed", json!({ "token": "a" }));
    emit("firebase.messaging.tokenRefreshed", json!({ "token": "" }));
    m.off(id);
    emit("firebase.messaging.tokenRefreshed", json!({ "token": "b" }));
    assert_eq!(
        receive.try_iter().collect::<Vec<_>>(),
        [json!({ "token": "a" })]
    );
}

#[test]
fn a_host_that_dispatches_reaches_the_typed_listeners_of_its_messaging() {
    let m = Messaging::new(Arc::new(PureHost));
    let heard = Heard::default();
    let (sink, stranger) = (heard.clone(), heard.clone());
    let listening = m.on_token_refresh(move |token| sink.push(json!(token)));
    let _other = Messaging::new(Arc::new(PureHost))
        .on_token_refresh(move |token| stranger.push(json!(["stranger", token])));
    let token = json!({ "token": "a" });
    assert!(m.dispatch("firebase.messaging.tokenRefreshed", &token));
    assert!(m.dispatch("firebase.messaging.deletedMessages", &json!({})));
    assert!(!m.dispatch("firebase.messaging.madeUp", &token));
    drop(listening);
    m.dispatch("firebase.messaging.tokenRefreshed", &token);
    assert_eq!(heard.all(), [json!("a")]);
}

#[tokio::test]
async fn without_native_code_calls_are_unavailable_and_subscriptions_do_nothing() {
    for m in [Messaging::new(Arc::new(PureHost)), Messaging::default()] {
        assert!(!m.is_supported().await);
        let codes = [
            m.token().await.err(),
            m.delete_token(sender()).await.err(),
            m.register().await.err(),
            m.unregister().await.err(),
            m.permission().await.err(),
            m.has_permission().await.err(),
            m.get_notification_settings().await.err(),
            m.request_permission().await.err(),
            m.request_notification_settings(&every_permission())
                .await
                .err(),
            m.is_auto_init_enabled().await.err(),
            m.set_auto_init_enabled(true).await.err(),
            m.register_device_for_remote_messages().await.err(),
            m.unregister_device_for_remote_messages().await.err(),
            m.is_device_registered_for_remote_messages().await.err(),
            m.get_apns_token().await.err(),
            m.set_apns_token("0a", ApnsTokenType::Sandbox).await.err(),
            m.get_initial_notification().await.err(),
            m.get_did_open_settings_for_notification().await.err(),
            m.set_foreground_notification_presentation_options(
                ForegroundPresentationOptions::default(),
            )
            .await
            .err(),
            m.create_channel(&NotificationChannel::new("i", "n"))
                .await
                .err(),
            m.is_delivery_metrics_export_to_big_query_enabled()
                .await
                .err(),
            m.set_delivery_metrics_export_to_big_query(true).await.err(),
            m.is_notification_delegation_enabled().await.err(),
            m.set_notification_delegation_enabled(true).await.err(),
            m.subscribe("news").await.err(),
            m.close("i").await.err(),
        ];
        for error in codes {
            assert_eq!(error.unwrap().code, "core/unavailable");
        }
        m.set_background_message_handler(|_| async { BackgroundResult::NewData });
        m.set_open_settings_for_notifications_handler(|_| {});
        drop((
            m.on_message(|_| {}),
            m.on_notification_opened_app(|_| {}),
            m.on_token_refresh(|_| {}),
            m.on_registered(|_| {}),
            m.on_unregistered(|_| {}),
            m.on_deleted_messages(|| {}),
            m.on_message_sent(|_| {}),
            m.on_send_error(|_| {}),
        ));
    }
}

#[test]
fn the_statics_are_those_of_react_native_firebase() {
    assert_eq!(AuthorizationStatus::NotDetermined as i8, -1);
    assert_eq!(AuthorizationStatus::Ephemeral as i8, 3);
    assert_eq!(NotificationAndroidPriority::Min as i8, -2);
    assert_eq!(NotificationAndroidPriority::Max as i8, 2);
    assert_eq!(NotificationAndroidVisibility::Secret as i8, -1);
    assert_eq!(MessagePriority::Normal as i8, 2);
}
