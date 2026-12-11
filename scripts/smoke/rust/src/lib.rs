use std::{
    future::{Future, poll_fn},
    pin::{Pin, pin},
    sync::Arc,
    task::Poll,
    time::Duration,
};

use nsh_core::prelude::*;
use nsh_firebase_core::{FirebaseError, FirebaseOptions, initialize_app};
use serde_json::json;

mod probes;

const LIMIT: Duration = Duration::from_secs(10);

type Probe = Pin<Box<dyn Future<Output = Result<(), FirebaseError>>>>;

#[native_module("smoke/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

#[component]
pub fn App() -> impl IntoElement {
    spawn(run());
    view().flex_1().child(text("Firebase smoke"))
}

async fn run() {
    let app = initialize_app(FirebaseOptions::demo(), "[DEFAULT]").expect("the demo options");
    let signed_out =
        initialize_app(FirebaseOptions::demo(), "signed-out").expect("the demo options");
    let probes = probes::all(&app, &signed_out);
    let count = probes.len();
    for (name, probe) in probes {
        let outcome = match within(LIMIT, probe).await {
            None => "hung".to_owned(),
            Some(Ok(())) => "answered".to_owned(),
            Some(Err(error)) => error.code,
        };
        report(json!({ "name": name, "outcome": outcome }));
    }
    report(json!({ "done": count }));
}

fn report(result: serde_json::Value) {
    log::warn!("NSHFB-RESULT {result}");
}

async fn within<T>(limit: Duration, future: impl Future<Output = T>) -> Option<T> {
    let mut future = pin!(future);
    let mut deadline = pin!(timer(limit));
    poll_fn(|cx| match future.as_mut().poll(cx) {
        Poll::Ready(value) => Poll::Ready(Some(value)),
        Poll::Pending => deadline.as_mut().poll(cx).map(|_| None),
    })
    .await
}

fn answered(correct: bool) -> Result<(), FirebaseError> {
    if correct {
        Ok(())
    } else {
        Err(FirebaseError::new("smoke/wrong-answer", "a wrong answer"))
    }
}
