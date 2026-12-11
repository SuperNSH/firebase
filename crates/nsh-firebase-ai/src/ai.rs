use std::sync::Arc;

use nsh_firebase_core::{
    FirebaseApp,
    stream::{PlatformTransport, StreamTransport},
};

use crate::{
    backend::Backend,
    error::AIError,
    live::LiveGenerativeModel,
    model::GenerativeModel,
    requests::{LiveModelParams, ModelParams, RequestOptions},
    template::TemplateGenerativeModel,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AIOptions {
    pub backend: Backend,
    pub use_limited_use_app_check_tokens: bool,
}

#[derive(Clone)]
pub struct AI {
    pub app: Arc<FirebaseApp>,
    pub options: AIOptions,
    pub(crate) transport: Arc<dyn StreamTransport>,
}

impl AI {
    pub fn google_ai(app: &Arc<FirebaseApp>) -> Self {
        get_ai(app, AIOptions::default())
    }

    pub fn agent_platform(app: &Arc<FirebaseApp>, location: Option<&str>) -> Self {
        get_ai(
            app,
            AIOptions {
                backend: Backend::agent_platform(location),
                ..AIOptions::default()
            },
        )
    }

    pub fn with_transport(mut self, transport: Arc<dyn StreamTransport>) -> Self {
        self.transport = transport;
        self
    }

    pub fn backend(&self) -> &Backend {
        &self.options.backend
    }

    pub fn location(&self) -> &str {
        match &self.options.backend {
            Backend::GoogleAI => "",
            Backend::AgentPlatform { location } => location,
        }
    }
}

pub fn get_ai(app: &Arc<FirebaseApp>, options: AIOptions) -> AI {
    AI {
        app: Arc::clone(app),
        options,
        transport: Arc::new(PlatformTransport),
    }
}

pub fn get_generative_model(
    ai: &AI,
    params: ModelParams,
    request_options: RequestOptions,
) -> Result<GenerativeModel, AIError> {
    GenerativeModel::new(ai, params, request_options)
}

pub fn get_live_generative_model(
    ai: &AI,
    params: LiveModelParams,
) -> Result<LiveGenerativeModel, AIError> {
    LiveGenerativeModel::new(ai, params)
}

pub fn get_template_generative_model(
    ai: &AI,
    request_options: RequestOptions,
) -> Result<TemplateGenerativeModel, AIError> {
    TemplateGenerativeModel::new(ai, request_options)
}
