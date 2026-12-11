use std::{cell::Cell, collections::BTreeMap, rc::Rc};

use nsh_firebase_core::FirebaseError;
use serde_json::Value as JsonValue;

use crate::{InAppMessaging, Report};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InAppMessageType {
    Banner,
    Modal,
    Card,
    ImageOnly,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DismissType {
    Swipe,
    #[default]
    ClickedCancel,
    Auto,
    Unknown,
}

impl DismissType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Swipe => "swipe",
            Self::ClickedCancel => "clickedCancel",
            Self::Auto => "auto",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InAppMessageText {
    pub text: String,
    pub hex_color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InAppMessageAction {
    pub id: String,
    pub action_url: Option<String>,
    pub button_text: Option<String>,
    pub button_text_hex_color: Option<String>,
    pub button_background_hex_color: Option<String>,
}

#[derive(Clone)]
pub struct InAppMessage {
    pub content: JsonValue,
    ended: Rc<Cell<bool>>,
}

fn text(value: &JsonValue, field: &str) -> Option<String> {
    value.get(field)?.as_str().map(str::to_owned)
}

impl InAppMessage {
    pub(crate) fn new(content: JsonValue) -> Self {
        Self {
            content,
            ended: Rc::default(),
        }
    }

    pub fn campaign_id(&self) -> &str {
        self.content["campaign"]["campaignId"]
            .as_str()
            .unwrap_or_default()
    }

    pub fn message_type(&self) -> InAppMessageType {
        match self.content["messageType"].as_str() {
            Some("banner") => InAppMessageType::Banner,
            Some("modal") => InAppMessageType::Modal,
            Some("card") => InAppMessageType::Card,
            Some("imageOnly") => InAppMessageType::ImageOnly,
            _ => InAppMessageType::Unknown,
        }
    }

    pub fn title(&self) -> Option<InAppMessageText> {
        self.styled("title")
    }

    pub fn body(&self) -> Option<InAppMessageText> {
        self.styled("body")
    }

    pub fn image_url(&self) -> Option<String> {
        text(&self.content, "imageUrl")
    }

    pub fn landscape_image_url(&self) -> Option<String> {
        text(&self.content, "landscapeImageUrl")
    }

    pub fn background_hex_color(&self) -> Option<String> {
        text(&self.content, "backgroundHexColor")
    }

    pub fn action(&self) -> Option<InAppMessageAction> {
        self.action_of("action")
    }

    pub fn primary_action(&self) -> Option<InAppMessageAction> {
        self.action_of("primaryAction")
    }

    pub fn secondary_action(&self) -> Option<InAppMessageAction> {
        self.action_of("secondaryAction")
    }

    pub fn data(&self) -> BTreeMap<String, String> {
        let data = self.content["data"].as_object();
        data.into_iter()
            .flatten()
            .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
            .collect()
    }

    fn styled(&self, field: &str) -> Option<InAppMessageText> {
        let value = self.content.get(field)?;
        Some(InAppMessageText {
            text: text(value, "text")?,
            hex_color: text(value, "hexColor"),
        })
    }

    fn action_of(&self, field: &str) -> Option<InAppMessageAction> {
        let value = self.content.get(field)?;
        Some(InAppMessageAction {
            id: text(value, "id")?,
            action_url: text(value, "actionUrl"),
            button_text: text(value, "buttonText"),
            button_text_hex_color: text(value, "buttonTextHexColor"),
            button_background_hex_color: text(value, "buttonBackgroundHexColor"),
        })
    }

    pub async fn impress(&self) -> Result<(), FirebaseError> {
        InAppMessaging
            .report(self.campaign_id(), Report::Impression, None)
            .await
    }

    pub async fn click(&self, action_id: &str) -> Result<(), FirebaseError> {
        self.end(Report::Click, action_id).await
    }

    pub async fn dismiss(&self, kind: DismissType) -> Result<(), FirebaseError> {
        self.end(Report::Dismiss, kind.as_str()).await
    }

    pub async fn report_error(&self, reason: &str) -> Result<(), FirebaseError> {
        self.end(Report::Error, reason).await
    }

    async fn end(&self, action: Report, detail: &str) -> Result<(), FirebaseError> {
        if self.ended.replace(true) {
            return Ok(());
        }
        InAppMessaging
            .report(self.campaign_id(), action, Some(detail))
            .await
    }
}
