use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, SystemTime},
};

use nsh_core::prelude::*;
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_firebase_core::{FirebaseError, FirebaseHost, host::HostCallFuture};
use nsh_firebase_crashlytics::{Crashlytics, crash_boundary, install_panic_hook};
use nsh_testing::Headless;
use serde_json::{Value, json};

static REPORTS: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static EARLIER_HOOK: AtomicU32 = AtomicU32::new(0);

struct Reports;

impl FirebaseHost for Reports {
    fn call(&self, _name: &str, args: Value) -> HostCallFuture {
        REPORTS.lock().unwrap().push(args);
        Box::pin(std::future::ready(Ok(json!({}))))
    }

    fn post(&self, _name: &str, _args: Value) -> Result<(), FirebaseError> {
        Ok(())
    }
}

fn start(root: Root) -> Headless {
    let mut config = EngineConfig::new(root);
    config.clock = Clock::manual(SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000));
    Headless::start(config).unwrap()
}

fn failing(message: &'static str) -> impl IntoElement {
    let failed = signal(false);
    view()
        .child(text(move || {
            if failed.get() {
                panic!("{message}");
            }
            "working".to_owned()
        }))
        .child(
            view()
                .test_id("fail")
                .on_press(move || failed.set(true))
                .child(text("fail")),
        )
}

#[component]
fn BoundaryApp() -> impl IntoElement {
    let crashlytics = Crashlytics::new(Arc::new(Reports));
    crash_boundary(
        &crashlytics,
        || failing("in a boundary"),
        |_, _| text("recovered"),
    )
}

#[component]
fn HookedApp() -> impl IntoElement {
    let crashlytics = Crashlytics::new(Arc::new(Reports));
    install_panic_hook(&crashlytics).unwrap();
    install_panic_hook(&crashlytics).unwrap();
    crash_boundary(
        &crashlytics,
        || failing("in the hook"),
        |_, _| text("recovered"),
    )
}

fn reports_after_failing(root: Root) -> Vec<Value> {
    REPORTS.lock().unwrap().clear();
    let mut app = start(root);
    app.wait_for("text:working").unwrap();
    app.press("id:fail").unwrap();
    app.wait_for("text:recovered").unwrap();
    app.run_for(Duration::from_millis(50)).unwrap();
    REPORTS.lock().unwrap().clone()
}

#[test]
fn a_panic_is_recorded_once_and_the_earlier_hook_still_runs() {
    std::panic::set_hook(Box::new(|_| {
        EARLIER_HOOK.fetch_add(1, Ordering::SeqCst);
    }));
    let off_engine = install_panic_hook(&Crashlytics::new(Arc::new(Reports)));
    assert_eq!(off_engine.unwrap_err().code, "core/unavailable");

    let bounded = reports_after_failing(Root::of::<BoundaryApp>());
    assert_eq!(bounded.len(), 1);
    assert_eq!(bounded[0]["message"], "in a boundary");
    assert_eq!(bounded[0]["name"], "panic");
    assert_eq!(EARLIER_HOOK.load(Ordering::SeqCst), 1);

    let hooked = reports_after_failing(Root::of::<HookedApp>());
    assert_eq!(hooked.len(), 1);
    assert_eq!(hooked[0]["message"], "in the hook");
    assert_eq!(hooked[0]["fatal"], true);
    let file = hooked[0]["frames"][0]["file"].as_str().unwrap();
    assert!(file.ends_with("panic_ui.rs"), "{file}");
    assert!(
        hooked[0]["stack"]
            .as_str()
            .is_some_and(|stack| !stack.is_empty())
    );
    assert_eq!(EARLIER_HOOK.load(Ordering::SeqCst), 2);
}
