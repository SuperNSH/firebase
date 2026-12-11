use nsh_firebase_core::wire_gen::codes::ai as codes;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};

use crate::{
    enums::{Language, MediaResolution, Outcome, Role},
    error::AIError,
};

record! {
    VideoMetadata {
        start_offset: String,
        end_offset: String,
    }
    SpeechMetadata {
        speaker: String,
        style: String,
    }
    PartMediaResolution {
        level: MediaResolution,
    }
    ExecutableCode {
        language: Language,
        code: String,
    }
    CodeExecutionResult {
        outcome: Outcome,
        output: String,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GenerativeContentBlob {
    pub mime_type: String,
    pub data: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub will_continue: Option<bool>,
}

impl GenerativeContentBlob {
    pub fn new(mime_type: &str, base64: &str) -> Self {
        Self {
            mime_type: mime_type.to_owned(),
            data: base64.to_owned(),
            will_continue: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileData {
    pub mime_type: String,
    pub file_uri: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FunctionCall {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub args: Map<String, JsonValue>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FunctionResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub response: Map<String, JsonValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<Part>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Part {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inline_data: Option<GenerativeContentBlob>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_data: Option<FileData>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function_call: Option<FunctionCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function_response: Option<FunctionResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub executable_code: Option<ExecutableCode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_execution_result: Option<CodeExecutionResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thought: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thought_signature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_metadata: Option<VideoMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_resolution: Option<PartMediaResolution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speech_metadata: Option<SpeechMetadata>,
    #[serde(flatten)]
    pub unknown: Map<String, JsonValue>,
}

impl Part {
    pub fn text(text: &str) -> Self {
        Self {
            text: Some(text.to_owned()),
            ..Self::default()
        }
    }

    pub fn inline_data(mime_type: &str, base64: &str) -> Self {
        Self {
            inline_data: Some(GenerativeContentBlob::new(mime_type, base64)),
            ..Self::default()
        }
    }

    pub fn file_data(mime_type: &str, file_uri: &str) -> Self {
        Self {
            file_data: Some(FileData {
                mime_type: mime_type.to_owned(),
                file_uri: file_uri.to_owned(),
            }),
            ..Self::default()
        }
    }

    pub fn function_call(call: FunctionCall) -> Self {
        Self {
            function_call: Some(call),
            ..Self::default()
        }
    }

    pub fn function_response(response: FunctionResponse) -> Self {
        Self {
            function_response: Some(response),
            ..Self::default()
        }
    }

    pub(crate) fn is_thought(&self) -> bool {
        self.thought == Some(true)
    }

    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Content {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    pub parts: Vec<Part>,
}

impl Content {
    pub fn new(role: Role, parts: Vec<Part>) -> Self {
        Self {
            role: Some(role),
            parts,
        }
    }

    pub fn user(text: &str) -> Self {
        Self::new(Role::User, vec![Part::text(text)])
    }

    pub fn model(text: &str) -> Self {
        Self::new(Role::Model, vec![Part::text(text)])
    }

    pub fn system(text: &str) -> Self {
        Self::new(Role::System, vec![Part::text(text)])
    }

    pub fn function(responses: Vec<FunctionResponse>) -> Self {
        let parts = responses.into_iter().map(Part::function_response);
        Self::new(Role::Function, parts.collect())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum MessageInput {
    Text(String),
    Parts(Vec<Part>),
}

impl From<&str> for MessageInput {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for MessageInput {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<Vec<Part>> for MessageInput {
    fn from(parts: Vec<Part>) -> Self {
        Self::Parts(parts)
    }
}

impl From<Part> for MessageInput {
    fn from(part: Part) -> Self {
        Self::Parts(vec![part])
    }
}

pub(crate) fn format_new_content(message: MessageInput) -> Result<Content, AIError> {
    let parts = match message {
        MessageInput::Text(text) => vec![Part::text(&text)],
        MessageInput::Parts(parts) => parts,
    };
    let responses = parts
        .iter()
        .filter(|part| part.function_response.is_some())
        .count();
    if parts.is_empty() {
        return Err(AIError::new(
            codes::INVALID_CONTENT,
            "no content is provided for the message",
        ));
    }
    if responses > 0 && responses < parts.len() {
        return Err(AIError::new(
            codes::INVALID_CONTENT,
            "a message with a functionResponse part holds only functionResponse parts",
        ));
    }
    let role = if responses > 0 {
        Role::Function
    } else {
        Role::User
    };
    Ok(Content::new(role, parts))
}

fn fields_of(part: &Part) -> [(&'static str, bool); 6] {
    [
        ("text", part.text.is_some()),
        ("inlineData", part.inline_data.is_some()),
        ("functionCall", part.function_call.is_some()),
        ("functionResponse", part.function_response.is_some()),
        ("thought", part.is_thought()),
        (
            "thoughtSignature",
            part.thought_signature
                .as_ref()
                .is_some_and(|signature| !signature.is_empty()),
        ),
    ]
}

fn rules_of(role: &Role) -> Option<(&'static [&'static str], &'static [Role])> {
    match role {
        Role::User => Some((&["text", "inlineData", "functionResponse"], &[Role::Model])),
        Role::Function => Some((&["functionResponse"], &[Role::Model])),
        Role::Model => Some((
            &["text", "functionCall", "thought", "thoughtSignature"],
            &[Role::User, Role::Function],
        )),
        Role::System => Some((&["text"], &[])),
        Role::Unknown(_) => None,
    }
}

pub(crate) fn validate_chat_history(history: &[Content]) -> Result<(), AIError> {
    let invalid = |message: String| Err(AIError::new(codes::INVALID_CONTENT, message));
    let mut previous: Option<&Role> = None;
    for content in history {
        let rules = content
            .role
            .as_ref()
            .and_then(|role| Some((role, rules_of(role)?)));
        let Some((role, (fields, roles_before))) = rules else {
            return invalid(
                "each content has one of the roles user, model, function, system".to_owned(),
            );
        };
        if previous.is_none() && *role != Role::User {
            return invalid(format!(
                "the first content has the role 'user', not '{role}'"
            ));
        }
        if content.parts.is_empty() {
            return invalid("each content has at least one part".to_owned());
        }
        let refused = content
            .parts
            .iter()
            .flat_map(fields_of)
            .find(|(field, held)| *held && !fields.contains(field));
        if let Some((field, _)) = refused {
            return invalid(format!(
                "a content with the role '{role}' cannot hold a '{field}' part"
            ));
        }
        if let Some(previous) = previous
            && !roles_before.contains(previous)
        {
            return invalid(format!(
                "a content with the role '{role}' cannot follow one with the role '{previous}'"
            ));
        }
        previous = Some(role);
    }
    Ok(())
}
