use nsh_firebase_core::{
    error::{FirebaseError, HOST_ERROR},
    wire_gen::{CrashlyticsRecordErrorArgs, StackFrame},
};
use serde_json::Value as JsonValue;

pub const UNAVAILABLE: &str = nsh_firebase_core::error::UNAVAILABLE;

pub const NEEDS_NATIVE_TIER: &str = "Firebase Crashlytics needs the native tier: iOS/Android host with firebase.crashlytics.* handlers (Crashlytics has no REST — no honest pure tier exists)";

pub mod wire {
    use nsh_firebase_core::{wire::WireCall, wire_gen};

    pub const LOG: &str = wire_gen::CrashlyticsLog::NAME;
    pub const SET_USER_ID: &str = wire_gen::CrashlyticsSetUserId::NAME;
    pub const SET_CUSTOM_KEY: &str = wire_gen::CrashlyticsSetCustomKey::NAME;
    pub const RECORD_ERROR: &str = wire_gen::CrashlyticsRecordError::NAME;
    pub const SEND_UNSENT_REPORTS: &str = wire_gen::CrashlyticsSendUnsentReports::NAME;
    pub const DID_CRASH: &str = wire_gen::CrashlyticsDidCrashDuringPreviousExecution::NAME;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ErrorFrame {
    pub file: String,
    pub line: i64,
    pub column: Option<i64>,
    pub method: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordError {
    pub code: Option<i64>,
    pub message: String,
    pub stack: Option<String>,
    pub name: Option<String>,
    pub frames: Vec<ErrorFrame>,
    pub fatal: Option<bool>,
    pub reason: Option<String>,
    pub information: Vec<String>,
}

impl RecordError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code: Some(code),
            message: message.into(),
            ..Self::default()
        }
    }

    pub fn message(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ..Self::default()
        }
    }

    pub fn stack(mut self, stack: impl Into<String>) -> Self {
        self.stack = Some(stack.into());
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn frame(mut self, frame: ErrorFrame) -> Self {
        self.frames.push(frame);
        self
    }

    pub fn fatal(mut self, fatal: bool) -> Self {
        self.fatal = Some(fatal);
        self
    }

    pub fn reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    pub fn information(mut self, line: impl Into<String>) -> Self {
        self.information.push(line.into());
        self
    }

    pub(crate) fn args(&self) -> CrashlyticsRecordErrorArgs {
        let frames: Vec<StackFrame> = self
            .frames
            .iter()
            .map(|frame| StackFrame {
                file: frame.file.clone(),
                line: frame.line,
                column: frame.column,
                method: frame.method.clone(),
            })
            .collect();
        CrashlyticsRecordErrorArgs {
            message: self.message.clone(),
            code: self.code.map(JsonValue::from),
            name: self.name.clone(),
            stack: self.stack.clone(),
            frames: (!frames.is_empty()).then_some(frames),
            fatal: self.fatal,
            reason: self.reason.clone(),
            information: (!self.information.is_empty()).then(|| self.information.clone()),
        }
    }
}

pub(crate) fn is_custom_value(value: &JsonValue) -> bool {
    value.is_string() || value.is_number() || value.is_boolean()
}

pub(crate) fn named(error: FirebaseError) -> FirebaseError {
    let unhandled = error.code == HOST_ERROR && error.message.contains("handles no ");
    if error.code != UNAVAILABLE && !unhandled {
        return error;
    }
    FirebaseError {
        code: UNAVAILABLE.to_owned(),
        message: NEEDS_NATIVE_TIER.to_owned(),
        native_code: Some("ERR_FEATURE_UNAVAILABLE_ON_PLATFORM".to_owned()),
    }
}
