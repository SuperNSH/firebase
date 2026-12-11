#[path = "../../nsh-firebase-messaging/tests/support/listening.rs"]
mod listening;
#[path = "../../nsh-firebase-messaging/tests/support/vectors.rs"]
mod vectors;

use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex},
};

use listening::{Listening, emit, payloads};
use nsh_firebase_core::{lock, set_default_host};
use nsh_firebase_in_app_messaging::{
    DismissType, InAppMessage, InAppMessageType, InAppMessaging, Report,
};
use serde_json::{Value, json};
use vectors::{Fake, check_call};

const PRODUCT: &str = "inAppMessaging";

static TURN: Mutex<()> = Mutex::new(());

fn run(work: impl Future<Output = ()>) {
    let _turn = lock(&TURN);
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(work);
    set_default_host(None);
}

fn install() -> Arc<Fake> {
    let fake = Fake::new(PRODUCT, 0);
    set_default_host(Some(Arc::new(Listening(fake.clone()))));
    fake
}

#[derive(Clone, Default)]
struct Heard(Rc<RefCell<Vec<Value>>>);

impl Heard {
    fn push(&self, value: Value) {
        self.0.borrow_mut().push(value);
    }
}

fn display(message: &Value) -> InAppMessage {
    let shown = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&shown);
    let _listening = InAppMessaging.on_message_display(move |message| {
        sink.replace(Some(message));
    });
    emit(
        "firebase.inAppMessaging.display",
        json!({ "message": message }),
    );
    shown.take().unwrap()
}

#[test]
fn every_call_emits_its_vector_and_maps_its_error() {
    run(async {
        let fake = install();
        let i = InAppMessaging;
        assert!(i.is_supported());
        check_call!(
            fake,
            "firebase.inAppMessaging.triggerEvent",
            i.trigger_event("sample")
        );
        check_call!(
            fake,
            "firebase.inAppMessaging.setSuppressed",
            i.set_suppressed(true)
        );
        check_call!(
            fake,
            "firebase.inAppMessaging.setDataCollectionEnabled",
            i.set_data_collection_enabled(true)
        );
        check_call!(fake, "firebase.inAppMessaging.status", i.status());
        check_call!(
            fake,
            "firebase.inAppMessaging.setCustomDisplay",
            i.set_custom_display_enabled(true)
        );
        check_call!(
            fake,
            "firebase.inAppMessaging.report",
            i.report("messageId", Report::Impression, Some("detail"))
        );
        assert!(fake.missing().is_empty());
        let status = i.status().await.unwrap();
        assert!(status.suppressed && status.data_collection_enabled);
        let error = i.trigger_event("").await.unwrap_err();
        assert_eq!(error.code, "core/invalid-argument");
    });
}

#[test]
fn every_event_reaches_its_listener_until_it_stops() {
    run(async {
        install();
        let i = InAppMessaging;
        let heard = Heard::default();
        let (impression, clicked, dismissed) = (heard.clone(), heard.clone(), heard.clone());
        let (failed, shown) = (heard.clone(), heard.clone());
        let listening = [
            i.on_message_impression(move |event| {
                impression.push(serde_json::to_value(event).unwrap());
            }),
            i.on_message_clicked(move |event| clicked.push(serde_json::to_value(event).unwrap())),
            i.on_message_dismissed(move |event| {
                dismissed.push(serde_json::to_value(event).unwrap());
            }),
            i.on_message_display_error(move |event| {
                failed.push(json!([event.campaign.campaign_id, event.error.code]));
            }),
            i.on_message_display(move |message| shown.push(json!({ "message": message.content }))),
        ];
        let mut expected = Vec::new();
        for event in ["impression", "clicked", "dismissed", "display"] {
            for payload in payloads(PRODUCT, event) {
                expected.push(payload.clone());
                emit(&format!("firebase.inAppMessaging.{event}"), payload);
            }
        }
        for payload in payloads(PRODUCT, "displayError") {
            emit("firebase.inAppMessaging.displayError", payload);
        }
        expected.push(json!(["campaignId", "messaging/unknown"]));
        drop(listening);
        for payload in payloads(PRODUCT, "impression") {
            emit("firebase.inAppMessaging.impression", payload);
        }
        assert_eq!(*heard.0.borrow(), expected);
    });
}

#[test]
fn a_message_the_app_displays_reports_one_end() {
    run(async {
        let fake = install();
        let content = json!({
            "campaign": { "campaignId": "c1" },
            "messageType": "card",
            "title": { "text": "Hi", "hexColor": "#000000" },
            "primaryAction": { "id": "primary", "actionUrl": "app://x" },
            "data": { "k": "v" },
        });
        let clicked = display(&content);
        let dismissed = display(&content);
        let broken = display(&content);
        assert_eq!(clicked.message_type(), InAppMessageType::Card);
        assert_eq!(clicked.title().unwrap().text, "Hi");
        assert!(clicked.body().is_none());
        assert_eq!(clicked.primary_action().unwrap().id, "primary");
        assert_eq!(clicked.data()["k"], "v");
        clicked.impress().await.unwrap();
        clicked.click("primary").await.unwrap();
        clicked.dismiss(DismissType::default()).await.unwrap();
        dismissed.dismiss(DismissType::Swipe).await.unwrap();
        dismissed.report_error("late").await.unwrap();
        broken.report_error("no image").await.unwrap();
        let reports: Vec<Value> = fake.calls().into_iter().map(|(_, args)| args).collect();
        assert_eq!(
            reports,
            [
                json!({ "messageId": "c1", "action": "impression" }),
                json!({ "messageId": "c1", "action": "click", "detail": "primary" }),
                json!({ "messageId": "c1", "action": "dismiss", "detail": "swipe" }),
                json!({ "messageId": "c1", "action": "error", "detail": "no image" }),
            ]
        );
        let unnamed = display(&json!({}));
        assert_eq!(unnamed.message_type(), InAppMessageType::Unknown);
        assert_eq!(
            unnamed.impress().await.unwrap_err().code,
            "core/invalid-argument"
        );
    });
}

#[test]
fn without_native_code_calls_are_unavailable_and_subscriptions_do_nothing() {
    run(async {
        set_default_host(None);
        let i = InAppMessaging;
        assert!(!i.is_supported());
        for error in [
            i.trigger_event("opened").await.err(),
            i.set_suppressed(true).await.err(),
            i.set_data_collection_enabled(true).await.err(),
            i.status().await.err(),
            i.set_custom_display_enabled(true).await.err(),
            i.report("m", Report::Click, None).await.err(),
        ] {
            assert_eq!(error.unwrap().code, "core/unavailable");
        }
        drop((
            i.on_message_impression(|_| {}),
            i.on_message_clicked(|_| {}),
            i.on_message_dismissed(|_| {}),
            i.on_message_display_error(|_| {}),
            i.on_message_display(|_| {}),
        ));
    });
}
