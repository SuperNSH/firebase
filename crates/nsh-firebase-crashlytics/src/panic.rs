use std::{
    backtrace::Backtrace,
    panic::PanicHookInfo,
    sync::{
        Once,
        atomic::{AtomicBool, Ordering},
    },
};

use nsh_core::{
    element::Reset,
    prelude::{AnyElement, ComponentError, IntoElements, Owner, catch_error, spawn, try_os},
};
use nsh_firebase_core::error::{FirebaseError, UNAVAILABLE};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::{
    crashlytics::Crashlytics,
    types::{ErrorFrame, RecordError},
};

static HOOK: Once = Once::new();
static REPORTS: std::sync::RwLock<Option<UnboundedSender<RecordError>>> =
    std::sync::RwLock::new(None);
static HOOKED: AtomicBool = AtomicBool::new(false);

pub fn install_panic_hook(crashlytics: &Crashlytics) -> Result<(), FirebaseError> {
    if try_os().is_none() {
        return Err(FirebaseError::new(
            UNAVAILABLE,
            "panics are recorded from a running app",
        ));
    }
    let (reports, mut arrived) = unbounded_channel();
    if let Ok(mut slot) = REPORTS.write() {
        *slot = Some(reports);
    }
    HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            send(info);
            previous(info);
        }));
    });
    HOOKED.store(true, Ordering::SeqCst);
    let crashlytics = crashlytics.clone();
    // why: NSH cancels a task with its component, and panics are recorded until the app ends.
    Owner::detached().run(|| {
        spawn(async move {
            while let Some(report) = arrived.recv().await {
                let _ = crashlytics.record_error(&report).await;
            }
        })
    });
    Ok(())
}

fn send(info: &PanicHookInfo<'_>) {
    // why: a panic inside a panic hook aborts the process, so this takes no lock it could wait for.
    if let Ok(slot) = REPORTS.try_read()
        && let Some(reports) = slot.as_ref()
    {
        let _ = reports.send(report(info));
    }
}

fn report(info: &PanicHookInfo<'_>) -> RecordError {
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic".to_owned());
    let mut error = RecordError::message(message).name("panic").fatal(true);
    if let Some(location) = info.location() {
        error = error.frame(ErrorFrame {
            file: location.file().to_owned(),
            line: i64::from(location.line()),
            column: Some(i64::from(location.column())),
            method: "panic".to_owned(),
        });
    }
    error.stack(Backtrace::force_capture().to_string())
}

pub fn crash_boundary<E: IntoElements, F: IntoElements>(
    crashlytics: &Crashlytics,
    view: impl Fn() -> E + 'static,
    fallback: impl Fn(ComponentError, Reset) -> F + 'static,
) -> AnyElement {
    let crashlytics = crashlytics.clone();
    catch_error(view, move |error, reset| {
        if !HOOKED.load(Ordering::SeqCst) {
            let report = RecordError::message(error.message.clone())
                .name("panic")
                .information(format!("component {}", error.component));
            let crashlytics = crashlytics.clone();
            Owner::detached().run(|| {
                spawn(async move {
                    let _ = crashlytics.record_error(&report).await;
                })
            });
        }
        fallback(error, reset)
    })
}
