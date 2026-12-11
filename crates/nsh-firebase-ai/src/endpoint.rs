use serde_json::Value as JsonValue;

use crate::{
    ai::AI,
    content::{Content, FunctionResponse},
    enums::Role,
    error::AIError,
    requests::{FunctionReference, RequestOptions, TemplateTool, Tool},
    response::GenerateContentResponse,
    stream::{GenerateContentStreamResult, read_response},
    transport::{ModelCall, call_model, stream_model},
};

const DEFAULT_MAX_CALLS: u32 = 10;

pub(crate) type References = Vec<(String, FunctionReference)>;

pub(crate) fn tool_references(tools: Option<&[Tool]>) -> References {
    tools
        .into_iter()
        .flatten()
        .filter_map(|tool| tool.function_declarations.as_ref())
        .flatten()
        .filter_map(|declared| Some((declared.name.clone(), declared.function_reference.clone()?)))
        .collect()
}

pub(crate) fn template_references(tools: Option<&[TemplateTool]>) -> References {
    tools
        .into_iter()
        .flatten()
        .flat_map(|tool| &tool.function_declarations)
        .filter_map(|declared| Some((declared.name.clone(), declared.function_reference.clone()?)))
        .collect()
}

type BodyOf = Box<dyn Fn(Vec<Content>) -> Result<JsonValue, AIError>>;

pub(crate) struct Endpoint {
    pub ai: AI,
    pub resource: String,
    pub generate_task: &'static str,
    pub stream_task: &'static str,
    pub references: References,
    pub body_of: BodyOf,
}

pub(crate) struct Answered<T> {
    pub result: T,
    pub added: Vec<Content>,
}

impl Endpoint {
    pub async fn generate(
        &self,
        contents: &[Content],
        options: &RequestOptions,
    ) -> Result<Answered<GenerateContentResponse>, AIError> {
        let send = async |added: &[Content]| {
            let call = self.call(self.generate_task, contents, added, options)?;
            generate(&self.ai, call).await
        };
        self.answer(options, send, async |response: &GenerateContentResponse| {
            Ok(response.clone())
        })
        .await
    }

    pub async fn stream(
        &self,
        contents: &[Content],
        options: &RequestOptions,
    ) -> Result<Answered<GenerateContentStreamResult>, AIError> {
        let open = async |added: &[Content]| {
            let call = self.call(self.stream_task, contents, added, options)?;
            generate_stream(&self.ai, call).await
        };
        self.answer(options, open, GenerateContentStreamResult::response)
            .await
    }

    fn call<'a>(
        &'a self,
        task: &'a str,
        contents: &[Content],
        added: &[Content],
        options: &'a RequestOptions,
    ) -> Result<ModelCall<'a>, AIError> {
        Ok(ModelCall {
            resource: &self.resource,
            task,
            body: (self.body_of)([contents, added].concat())?,
            options,
        })
    }

    async fn answer<T>(
        &self,
        options: &RequestOptions,
        send: impl AsyncFn(&[Content]) -> Result<T, AIError>,
        response_of: impl AsyncFn(&T) -> Result<GenerateContentResponse, AIError>,
    ) -> Result<Answered<T>, AIError> {
        let mut added = Vec::new();
        let mut result = send(&added).await?;
        if self.references.is_empty() {
            return Ok(Answered { result, added });
        }
        let most = options
            .max_sequential_function_calls
            .unwrap_or(DEFAULT_MAX_CALLS);
        for _ in 0..most {
            let response = response_of(&result).await?;
            let Some(responses) = self.call_functions(&response).await? else {
                break;
            };
            let asked = response
                .first_candidate()
                .and_then(|candidate| candidate.content.clone())
                .unwrap_or_default();
            added.push(Content {
                role: asked.role.or(Some(Role::Model)),
                ..asked
            });
            added.push(Content::function(responses));
            result = send(&added).await?;
        }
        Ok(Answered { result, added })
    }

    async fn call_functions(
        &self,
        response: &GenerateContentResponse,
    ) -> Result<Option<Vec<FunctionResponse>>, AIError> {
        let mut responses = Vec::new();
        for call in response.function_calls()? {
            let known = self.references.iter().rfind(|(name, _)| *name == call.name);
            let Some((_, reference)) = known else {
                return Ok(None);
            };
            responses.push(FunctionResponse {
                id: call.id.clone(),
                name: call.name.clone(),
                response: reference.call(call.args.clone()).await?,
                parts: None,
            });
        }
        Ok(Some(responses).filter(|responses| !responses.is_empty()))
    }
}

pub(crate) async fn generate(
    ai: &AI,
    call: ModelCall<'_>,
) -> Result<GenerateContentResponse, AIError> {
    read_response(ai.backend().is_google_ai(), call_model(ai, call).await?)
}

pub(crate) async fn generate_stream(
    ai: &AI,
    call: ModelCall<'_>,
) -> Result<GenerateContentStreamResult, AIError> {
    let messages = stream_model(ai, call).await?;
    Ok(GenerateContentStreamResult::new(
        ai.backend().is_google_ai(),
        messages,
    ))
}
