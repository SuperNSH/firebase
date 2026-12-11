use std::sync::Arc;

use nsh_firebase_core::FirebaseApp;

use crate::{AI, AIOptions, Backend, get_ai};

pub use crate::{AIError as VertexAIError, ai_error_code as vertex_ai_error_code};

pub const VERTEX_TYPE: &str = "vertexAI";

const DEFAULT_LOCATION: &str = "us-central1";

pub fn get_vertex_ai(app: &Arc<FirebaseApp>, location: Option<&str>) -> AI {
    get_ai(
        app,
        AIOptions {
            backend: Backend::agent_platform(Some(location.unwrap_or(DEFAULT_LOCATION))),
            ..AIOptions::default()
        },
    )
}
