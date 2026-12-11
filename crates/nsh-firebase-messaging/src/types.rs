use std::{collections::BTreeMap, future::Future, pin::Pin};

use nsh_firebase_core::error::FirebaseError;

pub use nsh_firebase_core::wire_gen::{
    FcmOptions, MessageNotification as RemoteMessageNotification,
    MessagingRequestPermissionArgs as IosPermissions, MessagingTokenArgs as TokenOptions,
    NotificationAndroid, NotificationIos, RemoteMessage,
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum AuthorizationStatus {
    NotDetermined = -1,
    Denied = 0,
    Authorized = 1,
    Provisional = 2,
    Ephemeral = 4,
}

impl AuthorizationStatus {
    pub(crate) fn from_reply(status: Option<&str>, permission: Permission) -> Option<Self> {
        match (status, permission) {
            (Some("notDetermined"), _) => Some(Self::NotDetermined),
            (Some("denied"), _) => Some(Self::Denied),
            (Some("authorized"), _) => Some(Self::Authorized),
            (Some("provisional"), _) => Some(Self::Provisional),
            (Some("ephemeral"), _) => Some(Self::Ephemeral),
            (_, Permission::Default) => Some(Self::NotDetermined),
            (_, Permission::Denied) => Some(Self::Denied),
            (_, Permission::Granted) => Some(Self::Authorized),
            (_, Permission::Unavailable) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum NotificationAndroidPriority {
    Min = -2,
    Low = -1,
    Default = 0,
    High = 1,
    Max = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum NotificationAndroidVisibility {
    Secret = -1,
    Private = 0,
    Public = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum MessagePriority {
    Unknown = 0,
    High = 1,
    Normal = 2,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationSettings {
    pub authorization_status: AuthorizationStatus,
    pub permission: Permission,
    pub settings: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ApnsTokenType {
    Prod,
    Sandbox,
    #[default]
    Unknown,
}

impl ApnsTokenType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Prod => "prod",
            Self::Sandbox => "sandbox",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationChannel {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub importance: i64,
}

impl NotificationChannel {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: None,
            importance: 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ForegroundPresentationOptions {
    pub alert: bool,
    pub badge: bool,
    pub sound: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackgroundResult {
    #[default]
    NewData,
    NoData,
    Failed,
}

impl BackgroundResult {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NewData => "newData",
            Self::NoData => "noData",
            Self::Failed => "failed",
        }
    }
}

pub(crate) type BackgroundWork = Pin<Box<dyn Future<Output = BackgroundResult>>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendErrorEvent {
    pub message_id: String,
    pub error: FirebaseError,
}
