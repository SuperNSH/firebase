use std::time::Duration;

use nsh_firebase_core::wire_gen::codes::ai as codes;
use serde_json::{Value as JsonValue, json};

use crate::{
    enums::InferenceMode, error::AIError, response::GenerateContentResponse,
    transport::read_message,
};

#[cfg_attr(
    all(not(target_arch = "wasm32"), not(test)),
    expect(
        dead_code,
        reason = "only the web has an on-device model to read the prompt"
    )
)]
pub(crate) struct Prompt {
    system: Option<String>,
    text: String,
    constraint: Option<JsonValue>,
}

pub(crate) async fn route(
    mode: &InferenceMode,
    body: &JsonValue,
) -> Result<Option<Prompt>, AIError> {
    match mode {
        InferenceMode::PreferOnDevice => {
            let prompt = prompt_of(body);
            let ready = prompt.is_some() && model::availability().await == "available";
            Ok(prompt.filter(|_| ready))
        }
        InferenceMode::OnlyOnDevice => {
            let prompt = prompt_of(body).ok_or_else(|| {
                unsupported("the on-device model takes one text prompt, without tools or files")
            })?;
            if model::availability().await == "unavailable" {
                return Err(unsupported("there is no on-device model here"));
            }
            Ok(Some(prompt))
        }
        _ => Ok(None),
    }
}

pub(crate) async fn generate(
    prompt: Prompt,
    limit: Duration,
) -> Result<GenerateContentResponse, AIError> {
    let text = model::prompt(&prompt, limit).await?;
    read_message(json!({
        "candidates": [{
            "content": { "role": "model", "parts": [{ "text": text }] },
            "finishReason": "STOP",
            "index": 0,
        }],
    }))
}

pub(crate) fn unsupported(message: &str) -> AIError {
    AIError::new(codes::UNSUPPORTED, message)
}

fn prompt_of(body: &JsonValue) -> Option<Prompt> {
    if body["tools"]
        .as_array()
        .is_some_and(|tools| !tools.is_empty())
    {
        return None;
    }
    let [content] = body["contents"].as_array()?.as_slice() else {
        return None;
    };
    let config = &body["generationConfig"];
    let constraint = config.get("responseJsonSchema").cloned();
    let kind = config["responseMimeType"].as_str();
    let plain = matches!(kind, None | Some("text/plain"));
    let json_by_schema = kind == Some("application/json") && constraint.is_some();
    if config.get("responseSchema").is_some() || !(plain || json_by_schema) {
        return None;
    }
    let system = match body.get("systemInstruction") {
        Some(instruction) if !instruction.is_null() => Some(text_of(instruction)?),
        _ => None,
    };
    Some(Prompt {
        system,
        text: text_of(content)?,
        constraint,
    })
}

fn text_of(content: &JsonValue) -> Option<String> {
    let parts = content["parts"].as_array()?;
    let texts: Option<Vec<&str>> = parts
        .iter()
        .map(|part| {
            let only_text = part.as_object()?.len() == 1;
            part["text"].as_str().filter(|_| only_text)
        })
        .collect();
    Some(texts?.join(""))
}

#[cfg(not(target_arch = "wasm32"))]
mod model {
    use std::time::Duration;

    use super::{Prompt, unsupported};
    use crate::error::AIError;

    pub(super) async fn availability() -> String {
        "unavailable".to_owned()
    }

    pub(super) async fn prompt(_prompt: &Prompt, _limit: Duration) -> Result<String, AIError> {
        Err(unsupported("there is no on-device model here"))
    }
}

#[cfg(target_arch = "wasm32")]
mod model {
    use std::{future::Future, time::Duration};

    use js_sys::{Array, Function, JSON, Object, Promise, Reflect};
    use nsh_firebase_core::{error::TIMEOUT, wire_gen::codes::ai as codes};
    use serde_json::json;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    use super::Prompt;
    use crate::error::AIError;

    const ASK: Duration = Duration::from_secs(10);

    async fn within(
        limit: Duration,
        work: impl Future<Output = Result<JsValue, JsValue>>,
    ) -> Result<Option<JsValue>, JsValue> {
        let global = js_sys::global();
        let set = method(&global, "setTimeout")?;
        let clear = method(&global, "clearTimeout")?;
        let millis = JsValue::from_f64(limit.as_millis() as f64);
        let mut timer = Ok(JsValue::UNDEFINED);
        let expired = Promise::new(&mut |resolve, _| {
            timer = set.call2(&global, &resolve, &millis);
        });
        let timer = timer?;
        let answer = tokio::select! {
            biased;
            answer = work => answer.map(Some),
            _ = JsFuture::from(expired) => Ok(None),
        };
        clear.call1(&global, &timer)?;
        answer
    }

    fn method(target: &JsValue, name: &str) -> Result<Function, JsValue> {
        Reflect::get(target, &JsValue::from_str(name))?.dyn_into()
    }

    fn language_model() -> Option<JsValue> {
        let found = Reflect::get(&js_sys::global(), &JsValue::from_str("LanguageModel")).ok()?;
        (!found.is_undefined() && !found.is_null()).then_some(found)
    }

    async fn resolved(value: JsValue) -> Result<JsValue, JsValue> {
        JsFuture::from(value.dyn_into::<Promise>()?).await
    }

    pub(super) async fn availability() -> String {
        let asked = async {
            let model = language_model().ok_or(JsValue::UNDEFINED)?;
            resolved(method(&model, "availability")?.call0(&model)?).await
        };
        within(ASK, asked)
            .await
            .ok()
            .flatten()
            .and_then(|answer| answer.as_string())
            .unwrap_or_else(|| "unavailable".to_owned())
    }

    fn failed(_: JsValue) -> AIError {
        AIError::new(codes::RESPONSE_ERROR, "the on-device model failed")
    }

    async fn run(prompt: &Prompt) -> Result<JsValue, JsValue> {
        let model = language_model().ok_or(JsValue::UNDEFINED)?;
        let options = Object::new();
        if let Some(system) = &prompt.system {
            let first = json!([{ "role": "system", "content": system }]).to_string();
            let first = JSON::parse(&first)?;
            Reflect::set(&options, &JsValue::from_str("initialPrompts"), &first)?;
        }
        let created = method(&model, "create")?.call1(&model, &options)?;
        let session = resolved(created).await?;
        let asked = Object::new();
        if let Some(constraint) = &prompt.constraint {
            let constraint = JSON::parse(&constraint.to_string())?;
            Reflect::set(
                &asked,
                &JsValue::from_str("responseConstraint"),
                &constraint,
            )?;
        }
        let arguments = Array::of2(&JsValue::from_str(&prompt.text), &asked);
        let answer =
            async { resolved(method(&session, "prompt")?.apply(&session, &arguments)?).await }
                .await;
        if let Ok(destroy) = method(&session, "destroy") {
            destroy.call0(&session)?;
        }
        answer
    }

    pub(super) async fn prompt(prompt: &Prompt, limit: Duration) -> Result<String, AIError> {
        let answer = within(limit, run(prompt)).await.map_err(failed)?;
        let answer = answer
            .ok_or_else(|| AIError::new(TIMEOUT, "the on-device model took too long to answer"))?;
        answer.as_string().ok_or_else(|| failed(JsValue::UNDEFINED))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(extra: JsonValue) -> JsonValue {
        let mut body = json!({
            "contents": [{ "role": "user", "parts": [{ "text": "one " }, { "text": "two" }] }],
            "generationConfig": {},
        });
        if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
            body.extend(extra.clone());
        }
        body
    }

    #[test]
    fn one_text_prompt_is_taken_on_device() {
        let body = request(json!({
            "systemInstruction": { "parts": [{ "text": "be brief" }] },
            "generationConfig": {
                "responseMimeType": "application/json",
                "responseJsonSchema": { "type": "boolean" },
            },
        }));
        let prompt = prompt_of(&body).unwrap();
        assert_eq!(prompt.text, "one two");
        assert_eq!(prompt.system.as_deref(), Some("be brief"));
        assert_eq!(prompt.constraint, Some(json!({ "type": "boolean" })));
    }

    #[test]
    fn what_the_model_cannot_take_goes_to_the_cloud() {
        let turn = json!({ "role": "user", "parts": [{ "text": "hi" }] });
        for extra in [
            json!({ "contents": [turn, turn] }),
            json!({ "contents": [{ "parts": [{ "inlineData": { "data": "", "mimeType": "image/png" } }] }] }),
            json!({ "tools": [{ "googleSearch": {} }] }),
            json!({ "generationConfig": { "responseSchema": { "type": "STRING" } } }),
            json!({ "generationConfig": { "responseMimeType": "application/json" } }),
        ] {
            assert!(prompt_of(&request(extra.clone())).is_none(), "{extra}");
        }
    }
}
