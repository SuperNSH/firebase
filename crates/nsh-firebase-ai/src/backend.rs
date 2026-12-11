use crate::enums::BackendType;

const API_VERSION: &str = "v1beta";
const DEFAULT_LOCATION: &str = "global";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Backend {
    #[default]
    GoogleAI,
    AgentPlatform {
        location: String,
    },
}

impl Backend {
    pub fn google_ai() -> Self {
        Self::GoogleAI
    }

    pub fn agent_platform(location: Option<&str>) -> Self {
        Self::AgentPlatform {
            location: location.unwrap_or(DEFAULT_LOCATION).to_owned(),
        }
    }

    pub fn backend_type(&self) -> BackendType {
        match self {
            Self::GoogleAI => BackendType::GoogleAi,
            Self::AgentPlatform { .. } => BackendType::AgentPlatform,
        }
    }

    pub(crate) fn is_google_ai(&self) -> bool {
        *self == Self::GoogleAI
    }

    pub(crate) fn resource_path(&self, project: &str) -> String {
        match self {
            Self::GoogleAI => format!("projects/{project}"),
            Self::AgentPlatform { location } => format!("projects/{project}/locations/{location}"),
        }
    }

    pub(crate) fn path(&self, project: &str) -> String {
        format!("{API_VERSION}/{}", self.resource_path(project))
    }

    pub(crate) fn model_name(&self, model: &str) -> String {
        match self {
            Self::GoogleAI if model.contains('/') => model.to_owned(),
            Self::GoogleAI => format!("models/{model}"),
            Self::AgentPlatform { .. } if !model.contains('/') => {
                format!("publishers/google/models/{model}")
            }
            Self::AgentPlatform { .. } if model.starts_with("models/") => {
                format!("publishers/google/{model}")
            }
            Self::AgentPlatform { .. } => model.to_owned(),
        }
    }

    pub(crate) fn socket_path(&self) -> String {
        let service = match self {
            Self::GoogleAI => "GenerativeService/BidiGenerateContent".to_owned(),
            Self::AgentPlatform { location } => {
                format!("LlmBidiService/BidiGenerateContent/locations/{location}")
            }
        };
        format!("ws/google.firebase.vertexai.{API_VERSION}.{service}")
    }
}
