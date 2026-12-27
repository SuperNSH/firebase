#[macro_use]
mod record;

mod ai;
mod backend;
mod chat;
mod content;
mod endpoint;
mod enums;
mod error;
mod live;
pub mod mime_types;
mod model;
mod on_device;
mod requests;
mod response;
mod schema;
mod stream;
mod template;
mod transport;
pub mod vertexai;

pub use crate::{
    ai::{
        AI, AIOptions, get_ai, get_generative_model, get_live_generative_model,
        get_template_generative_model,
    },
    backend::Backend,
    chat::{ChatSession, TemplateChatSession},
    content::*,
    enums::*,
    error::{AIError, CustomErrorData, ai_error_code},
    live::{
        LiveGenerativeModel, LiveServerContent, LiveServerMessage, LiveSession,
        LiveSessionResumptionUpdate, Transcription,
    },
    model::GenerativeModel,
    requests::*,
    response::*,
    schema::{JsonSchema, Schema, SchemaParams},
    stream::GenerateContentStreamResult,
    template::TemplateGenerativeModel,
};
