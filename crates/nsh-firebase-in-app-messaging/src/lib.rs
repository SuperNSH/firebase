mod display;

use std::rc::Rc;

use nsh_firebase_core::{
    FirebaseError, Subscription,
    error::INVALID_ARGUMENT,
    tiered::default_host,
    wire::{WireCall, call},
    wire_gen::{
        Empty, InAppMessagingDisplayErrorEvent, InAppMessagingReport, InAppMessagingReportArgs,
        InAppMessagingSetCustomDisplay, InAppMessagingSetCustomDisplayArgs,
        InAppMessagingSetDataCollectionEnabled, InAppMessagingSetDataCollectionEnabledArgs,
        InAppMessagingSetSuppressed, InAppMessagingSetSuppressedArgs, InAppMessagingStatus,
        InAppMessagingTriggerEvent, InAppMessagingTriggerEventArgs, events,
    },
};
use serde_json::Value as JsonValue;

pub use crate::display::{
    DismissType, InAppMessage, InAppMessageAction, InAppMessageText, InAppMessageType,
};
pub use nsh_firebase_core::wire_gen::{
    Campaign, InAppMessagingClickedEvent as ClickEvent,
    InAppMessagingDismissedEvent as DismissEvent, InAppMessagingImpressionEvent as ImpressionEvent,
    InAppMessagingStatusReply as Status,
};

#[derive(Debug, Clone, Copy, Default)]
pub struct InAppMessaging;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    Impression,
    Click,
    Dismiss,
    Error,
}

impl Report {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Impression => "impression",
            Self::Click => "click",
            Self::Dismiss => "dismiss",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DisplayErrorEvent {
    pub campaign: Campaign,
    pub error: FirebaseError,
}

pub fn get_in_app_messaging() -> InAppMessaging {
    InAppMessaging
}

async fn send<C: WireCall>(args: &C::Args) -> Result<C::Reply, FirebaseError> {
    call::<C>(&*default_host(), args).await
}

fn listen(event: &str, listener: impl Fn(&JsonValue) + 'static) -> Subscription {
    default_host().on(event, Rc::new(listener))
}

impl InAppMessaging {
    pub fn is_supported(&self) -> bool {
        default_host()
            .capabilities()
            .is_some_and(|capabilities| capabilities.lists(InAppMessagingStatus::NAME))
    }

    pub async fn trigger_event(&self, event_id: &str) -> Result<(), FirebaseError> {
        if event_id.is_empty() {
            return Err(FirebaseError::new(
                INVALID_ARGUMENT,
                "in_app_messaging.trigger_event needs a non-empty event",
            ));
        }
        let args = InAppMessagingTriggerEventArgs {
            name: event_id.to_owned(),
        };
        send::<InAppMessagingTriggerEvent>(&args).await?;
        Ok(())
    }

    pub async fn set_suppressed(&self, suppressed: bool) -> Result<(), FirebaseError> {
        send::<InAppMessagingSetSuppressed>(&InAppMessagingSetSuppressedArgs { suppressed })
            .await?;
        Ok(())
    }

    pub async fn set_data_collection_enabled(&self, enabled: bool) -> Result<(), FirebaseError> {
        let args = InAppMessagingSetDataCollectionEnabledArgs { enabled };
        send::<InAppMessagingSetDataCollectionEnabled>(&args).await?;
        Ok(())
    }

    pub async fn status(&self) -> Result<Status, FirebaseError> {
        send::<InAppMessagingStatus>(&Empty::default()).await
    }

    pub async fn set_custom_display_enabled(&self, enabled: bool) -> Result<(), FirebaseError> {
        send::<InAppMessagingSetCustomDisplay>(&InAppMessagingSetCustomDisplayArgs { enabled })
            .await?;
        Ok(())
    }

    pub async fn report(
        &self,
        message_id: &str,
        action: Report,
        detail: Option<&str>,
    ) -> Result<(), FirebaseError> {
        if message_id.is_empty() {
            return Err(FirebaseError::new(
                INVALID_ARGUMENT,
                "in_app_messaging.report needs a non-empty message id",
            ));
        }
        let args = InAppMessagingReportArgs {
            message_id: message_id.to_owned(),
            action: action.as_str().to_owned(),
            detail: detail.map(str::to_owned),
        };
        send::<InAppMessagingReport>(&args).await?;
        Ok(())
    }

    pub fn on_message_display(&self, listener: impl Fn(InAppMessage) + 'static) -> Subscription {
        listen(events::IN_APP_MESSAGING_DISPLAY, move |payload| {
            listener(InAppMessage::new(payload["message"].clone()));
        })
    }

    pub fn on_message_impression(
        &self,
        listener: impl Fn(ImpressionEvent) + 'static,
    ) -> Subscription {
        listen(events::IN_APP_MESSAGING_IMPRESSION, move |payload| {
            if let Ok(event) = serde_json::from_value(payload.clone()) {
                listener(event);
            }
        })
    }

    pub fn on_message_clicked(&self, listener: impl Fn(ClickEvent) + 'static) -> Subscription {
        listen(events::IN_APP_MESSAGING_CLICKED, move |payload| {
            if let Ok(event) = serde_json::from_value(payload.clone()) {
                listener(event);
            }
        })
    }

    pub fn on_message_dismissed(&self, listener: impl Fn(DismissEvent) + 'static) -> Subscription {
        listen(events::IN_APP_MESSAGING_DISMISSED, move |payload| {
            if let Ok(event) = serde_json::from_value(payload.clone()) {
                listener(event);
            }
        })
    }

    pub fn on_message_display_error(
        &self,
        listener: impl Fn(DisplayErrorEvent) + 'static,
    ) -> Subscription {
        listen(events::IN_APP_MESSAGING_DISPLAY_ERROR, move |payload| {
            let event = serde_json::from_value::<InAppMessagingDisplayErrorEvent>(payload.clone());
            if let Ok(event) = event {
                listener(DisplayErrorEvent {
                    campaign: event.campaign,
                    error: FirebaseError::new(&event.code, "the in-app message was not displayed"),
                });
            }
        })
    }
}
