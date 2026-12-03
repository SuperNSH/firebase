use nsh_firebase_core::error::FirebaseError;

pub const NEEDS_NATIVE_TIER: &str =
    "Firebase Messaging needs the native tier: iOS/Android host with firebase.messaging.* handlers";

pub mod wire {
    pub const TOKEN: &str = "firebase.messaging.token";
    pub const PERMISSION: &str = "firebase.messaging.permission";
    pub const REQUEST_PERMISSION: &str = "firebase.messaging.requestPermission";
    pub const SHOW: &str = "firebase.messaging.show";
    pub const CLOSE: &str = "firebase.messaging.close";
    pub const SET_BADGE: &str = "firebase.messaging.setBadge";
    pub const SUBSCRIBE: &str = "firebase.messaging.subscribe";
    pub const UNSUBSCRIBE: &str = "firebase.messaging.unsubscribe";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Permission {
    #[default]
    Default,
    Granted,
    Denied,
    Unavailable,
}

impl Permission {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Granted => "granted",
            Self::Denied => "denied",
            Self::Unavailable => "unavailable",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::Default,
            Self::Granted,
            Self::Denied,
            Self::Unavailable,
        ]
        .into_iter()
        .find(|permission| permission.as_str() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageNotification {
    pub id: String,
    pub title: String,
    pub body: String,
    pub silent: bool,
}

impl MessageNotification {
    pub fn new(id: impl Into<String>, title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            body: body.into(),
            silent: false,
        }
    }

    pub fn silent(mut self, silent: bool) -> Self {
        self.silent = silent;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Press,
    Message,
    Token,
}

impl Event {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Press => "press",
            Self::Message => "message",
            Self::Token => "token",
        }
    }

    pub const fn host_event(self) -> &'static str {
        match self {
            Self::Press => "firebase.messaging.press",
            Self::Message => "firebase.messaging.message",
            Self::Token => "firebase.messaging.tokenRefreshed",
        }
    }

    pub fn from_host_event(name: &str) -> Option<Self> {
        [Self::Press, Self::Message, Self::Token]
            .into_iter()
            .find(|event| event.host_event() == name)
    }
}

pub(crate) fn unavailable_error() -> FirebaseError {
    FirebaseError::from_host_code("ERR_FEATURE_UNAVAILABLE_ON_PLATFORM", NEEDS_NATIVE_TIER)
}
