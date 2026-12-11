use serde_json::{Map, Value as JsonValue, json};

use crate::{
    ai::AI,
    chat::TemplateChatSession,
    endpoint::{Endpoint, generate, generate_stream, template_references},
    error::AIError,
    model::{as_system, to_json},
    requests::{RequestOptions, StartTemplateChatParams, TemplateRequest, TemplateTool},
    response::GenerateContentResponse,
    stream::GenerateContentStreamResult,
    transport::{ModelCall, require_options},
};

fn wire_inputs(inputs: &Map<String, JsonValue>) -> JsonValue {
    let inputs = inputs.iter();
    JsonValue::Object(
        inputs
            .map(|(name, value)| (name.clone(), wire_input(value)))
            .collect(),
    )
}

fn wire_input(value: &JsonValue) -> JsonValue {
    match value {
        JsonValue::Array(items) => items.iter().map(wire_input).collect(),
        JsonValue::Object(fields) => match fields.get("inlineData") {
            Some(blob) => json!({
                "isInline": true,
                "mimeType": blob["mimeType"],
                "contents": blob["data"],
            }),
            None => wire_inputs(fields),
        },
        value => value.clone(),
    }
}

fn wire_tool(tool: &TemplateTool) -> JsonValue {
    let functions: Vec<JsonValue> = tool
        .function_declarations
        .iter()
        .filter_map(|declared| {
            let schema = declared.parameters.as_ref()?;
            Some(json!({ "name": declared.name, "inputSchema": schema }))
        })
        .collect();
    json!({ "templateFunctions": functions })
}

fn insert(
    body: &mut JsonValue,
    name: &str,
    value: Option<&impl serde::Serialize>,
) -> Result<(), AIError> {
    if let Some(value) = value {
        body[name] = to_json(value)?;
    }
    Ok(())
}

fn resource_of(template_id: &str) -> String {
    format!("templates/{template_id}")
}

#[derive(Clone)]
pub struct TemplateGenerativeModel {
    ai: AI,
    pub request_options: RequestOptions,
}

impl TemplateGenerativeModel {
    pub fn new(ai: &AI, request_options: RequestOptions) -> Result<Self, AIError> {
        require_options(ai)?;
        Ok(Self {
            ai: ai.clone(),
            request_options,
        })
    }

    pub async fn generate_content(
        &self,
        request: TemplateRequest,
        options: RequestOptions,
    ) -> Result<GenerateContentResponse, AIError> {
        let call = ModelCall {
            resource: &resource_of(&request.template_id),
            task: "templateGenerateContent",
            body: request_body(&request)?,
            options: &options.over(&self.request_options),
        };
        generate(&self.ai, call).await
    }

    pub async fn generate_content_stream(
        &self,
        request: TemplateRequest,
        options: RequestOptions,
    ) -> Result<GenerateContentStreamResult, AIError> {
        let call = ModelCall {
            resource: &resource_of(&request.template_id),
            task: "templateStreamGenerateContent",
            body: request_body(&request)?,
            options: &options.over(&self.request_options),
        };
        generate_stream(&self.ai, call).await
    }

    pub fn start_chat(
        &self,
        params: StartTemplateChatParams,
    ) -> Result<TemplateChatSession, AIError> {
        let mut base = json!({ "inputs": wire_inputs(&params.template_variables) });
        let tools = params.tools.as_deref();
        let wire_tools: Option<Vec<JsonValue>> =
            tools.map(|tools| tools.iter().map(wire_tool).collect());
        let instruction = params.system_instruction.map(as_system);
        insert(&mut base, "tools", wire_tools.as_ref())?;
        insert(&mut base, "toolConfig", params.tool_config.as_ref())?;
        insert(
            &mut base,
            "generationConfig",
            params.generation_config.as_ref(),
        )?;
        insert(&mut base, "safetySettings", params.safety_settings.as_ref())?;
        insert(&mut base, "systemInstruction", instruction.as_ref())?;
        let endpoint = Endpoint {
            ai: self.ai.clone(),
            resource: resource_of(&params.template_id),
            generate_task: "templateGenerateContent",
            stream_task: "templateStreamGenerateContent",
            references: template_references(tools),
            body_of: Box::new(move |contents| {
                let mut body = base.clone();
                insert(&mut body, "history", Some(&contents))?;
                Ok(body)
            }),
        };
        TemplateChatSession::new(endpoint, params.history, self.request_options.clone())
    }
}

fn request_body(request: &TemplateRequest) -> Result<JsonValue, AIError> {
    let mut body = json!({ "inputs": wire_inputs(&request.template_variables) });
    insert(&mut body, "toolConfig", request.tool_config.as_ref())?;
    Ok(body)
}
