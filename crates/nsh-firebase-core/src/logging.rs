use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::redact::redact;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Debug,
    Verbose,
    Info,
    Warn,
    Error,
    Silent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub level: LogLevel,
    pub message: String,
    pub kind: String,
}

type LogListener = Rc<dyn Fn(&LogEntry)>;

thread_local! {
    static THRESHOLD: Cell<LogLevel> = const { Cell::new(LogLevel::Warn) };
    static LISTENER: RefCell<Option<(LogListener, LogLevel)>> = const { RefCell::new(None) };
}

pub fn set_log_level(level: LogLevel) {
    THRESHOLD.set(level);
}

pub fn on_log(level: LogLevel, listener: impl Fn(&LogEntry) + 'static) {
    LISTENER.set(Some((Rc::new(listener), level)));
}

pub fn clear_log_listener() {
    LISTENER.set(None);
}

pub fn log(level: LogLevel, kind: &str, message: &str) {
    let entry = LogEntry {
        level,
        message: redact(message),
        kind: kind.to_owned(),
    };
    let listener = LISTENER.with_borrow(Clone::clone);
    if let Some((listener, lowest)) = listener
        && level >= lowest
    {
        listener(&entry);
    }
    if level < THRESHOLD.get() {
        return;
    }
    match level {
        LogLevel::Debug | LogLevel::Verbose => log::debug!("[{kind}] {}", entry.message),
        LogLevel::Info => log::info!("[{kind}] {}", entry.message),
        LogLevel::Warn => log::warn!("[{kind}] {}", entry.message),
        LogLevel::Error => log::error!("[{kind}] {}", entry.message),
        LogLevel::Silent => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listener_hears_redacted_entries_from_its_level_up() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&heard);
        on_log(LogLevel::Warn, move |entry| {
            sink.borrow_mut().push(entry.message.clone())
        });
        log(LogLevel::Info, "test", "quiet");
        log(
            LogLevel::Error,
            "test",
            "GET https://a.test/?key=secret failed",
        );
        clear_log_listener();
        log(LogLevel::Error, "test", "after");
        assert_eq!(
            *heard.borrow(),
            vec!["GET https://a.test/?[redacted] failed"]
        );
    }
}
