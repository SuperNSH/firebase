use std::{cell::Cell, rc::Rc, time::Duration};

use futures_util::future::FutureExt;
use nsh_firebase_ai::{
    AI, AIError, AIOptions, Content, ContentRequest, FunctionDeclaration, FunctionReference,
    FunctionResponse, GenerateContentRequest, GenerateContentResponse, GenerativeModel,
    InferenceMode, JsonSchema, ModelParams, Part, RequestOptions, Role, SchemaParams,
    ServerErrorKind, StartChatParams, StartTemplateChatParams, TemplateFunctionDeclaration,
    TemplateTool, Tool, get_ai, get_generative_model, get_template_generative_model, vertexai,
};
use nsh_firebase_core::FirebaseOptions;
use serde_json::{Map, Value as JsonValue, json};

use crate::support::{
    ai_of, candidate, code_of, demo_app, demo_app_with, gemini, list, name_of, offline, read,
    read_or_default, reply, run, said, vectors,
};

fn plain() -> RequestOptions {
    RequestOptions::default()
}

fn request_of(vector: &JsonValue) -> ContentRequest {
    match &vector["request"] {
        JsonValue::String(text) => text.as_str().into(),
        request => read::<GenerateContentRequest>(request).into(),
    }
}

async fn make(vector: &JsonValue) -> Result<(), AIError> {
    let ai = ai_of(vector);
    let model = || get_generative_model(&ai, read(&vector["params"]), plain());
    let template = get_template_generative_model(&ai, plain())?;
    let message = vector["request"].as_str();
    match vector["call"].as_str().unwrap() {
        "generateContent" => {
            let request = request_of(vector);
            model()?.generate_content(request, plain()).await?;
        }
        "countTokens" => {
            let counted = model()?.count_tokens(request_of(vector), plain()).await?;
            assert_eq!(counted.total_tokens, Some(1));
        }
        "chat" => {
            let chat = model()?.start_chat(read(&vector["chat"]))?;
            chat.send_message(message.unwrap(), plain()).await?;
        }
        "template" => {
            let request = read(&vector["request"]);
            template.generate_content(request, plain()).await?;
        }
        _ => {
            let chat = template.start_chat(read(&vector["chat"]))?;
            chat.send_message(message.unwrap(), plain()).await?;
        }
    }
    Ok(())
}

#[test]
fn every_request_vector_goes_out_as_both_languages_write_it() {
    let requests = vectors("requests");
    let mut body = candidate(json!([{ "text": "ok" }]));
    body["totalTokens"] = json!(1);
    let replies = list(&requests).iter().map(|_| reply(200, &body)).collect();
    let (results, sent) = run(replies, || async {
        let mut results = Vec::new();
        for vector in list(&vectors("requests")) {
            results.push(make(vector).await);
        }
        results
    });
    for (vector, result) in list(&requests).iter().zip(results) {
        assert_eq!(code_of(result), None, "{}", name_of(vector));
    }
    assert_eq!(sent.len(), list(&requests).len());
    for (vector, sent) in list(&requests).iter().zip(sent) {
        let name = name_of(vector);
        assert_eq!(sent.url, vector["url"].as_str().unwrap(), "{name}");
        assert_eq!(sent.body, vector["body"], "{name}");
    }
}

fn model_with(params: &JsonValue) -> GenerativeModel {
    let mut params: ModelParams = read_or_default(params);
    params.model = "gemini-x".to_owned();
    get_generative_model(&AI::google_ai(&demo_app()), params, plain()).unwrap()
}

#[test]
fn a_request_the_backend_cannot_take_is_refused_before_it_goes_out() {
    let (codes, sent) = run(Vec::new(), || async {
        let mut codes = Vec::new();
        for vector in list(&vectors("refusals")) {
            let model = model_with(&vector["params"]);
            codes.push(code_of(model.generate_content("hi", plain()).await));
        }
        codes
    });
    for (vector, code) in list(&vectors("refusals")).iter().zip(codes) {
        assert_eq!(
            code.as_deref(),
            vector["code"].as_str(),
            "{}",
            name_of(vector)
        );
    }
    assert!(sent.is_empty());
}

fn kind_name(kind: ServerErrorKind) -> &'static str {
    match kind {
        ServerErrorKind::InvalidApiKey => "invalid-api-key",
        ServerErrorKind::UnsupportedUserLocation => "unsupported-user-location",
        ServerErrorKind::ServiceApiNotEnabled => "service-api-not-enabled",
        ServerErrorKind::QuotaExceeded => "quota-exceeded",
        ServerErrorKind::ServerError => "server-error",
    }
}

fn read_out(response: &GenerateContentResponse) -> Result<JsonValue, AIError> {
    let calls = response.function_calls()?;
    let names: Vec<&str> = calls.iter().map(|call| call.name.as_str()).collect();
    Ok(json!({
        "text": response.text()?,
        "thoughtSummary": response.thought_summary()?,
        "functionCalls": names,
        "inlineData": response.inline_data_parts()?.len(),
    }))
}

fn error_out(error: &AIError) -> JsonValue {
    let mut out = json!({ "code": error.code });
    if let Some(kind) = error.kind() {
        out["kind"] = json!(kind_name(kind));
    }
    let data = error.custom_error_data.as_ref();
    if let Some(status) = data.and_then(|data| data.status) {
        out["status"] = json!(status);
    }
    out
}

#[test]
fn every_response_vector_reads_the_same() {
    let replies = list(&vectors("responses"))
        .iter()
        .map(|vector| reply(read(&vector["status"]), &vector["response"]))
        .collect();
    let (results, _) = run(replies, || async {
        let mut results = Vec::new();
        for vector in list(&vectors("responses")) {
            let params = ModelParams {
                model: "gemini-x".to_owned(),
                ..ModelParams::default()
            };
            let model = get_generative_model(&ai_of(vector), params, plain()).unwrap();
            let response = model.generate_content("hi", plain()).await;
            let read = response.and_then(|response| read_out(&response));
            results.push(read.unwrap_or_else(|error| error_out(&error)));
        }
        results
    });
    for (vector, result) in list(&vectors("responses")).iter().zip(results) {
        assert_eq!(result, vector["expect"], "{}", name_of(vector));
    }
}

fn in_mode(mode: InferenceMode) -> GenerativeModel {
    let params = ModelParams {
        model: "gemini-x".to_owned(),
        mode: Some(mode),
        ..ModelParams::default()
    };
    get_generative_model(&AI::google_ai(&demo_app()), params, plain()).unwrap()
}

#[test]
fn without_an_on_device_model_the_mode_decides_between_the_cloud_and_a_refusal() {
    let (answers, sent) = run(vec![said("from the cloud")], || async {
        let cloud = in_mode(InferenceMode::PreferOnDevice);
        let cloud = cloud.generate_content("hi", plain()).await;
        let only = in_mode(InferenceMode::OnlyOnDevice);
        vec![
            cloud.unwrap().text().unwrap(),
            only.generate_content("hi", plain()).await.unwrap_err().code,
            only.generate_content_stream("hi", plain())
                .await
                .err()
                .unwrap()
                .code,
            only.count_tokens("hi", plain()).await.unwrap_err().code,
            only.start_chat(StartChatParams::default())
                .err()
                .unwrap()
                .code,
        ]
    });
    assert_eq!(
        answers,
        [
            "from the cloud",
            "ai/unsupported",
            "ai/unsupported",
            "ai/unsupported",
            "ai/unsupported"
        ]
    );
    assert_eq!(sent.len(), 1);
}

#[test]
fn a_failure_keeps_what_the_service_sent_out_of_its_debug_text() {
    let body = json!({ "candidates": [{
        "finishReason": "SAFETY",
        "content": { "parts": [{ "text": "a secret" }] },
    }] });
    let (debug, _) = run(vec![reply(200, &body)], || async {
        let response = gemini().generate_content("hi", plain()).await.unwrap();
        let error = response.text().unwrap_err();
        let held = error.custom_error_data.clone().unwrap().response;
        assert_eq!(held, Some(response));
        format!("{error:?} {error}")
    });
    assert!(debug.contains("ai/response-error"));
    assert!(!debug.contains("a secret"));
}

#[test]
fn the_requests_carry_the_apps_identity_and_its_tokens() {
    let replies = vec![said("a"), said("b")];
    let (limited, sent) = run(replies, || async {
        let app = demo_app();
        let limited = Rc::new(Cell::new(None));
        let told = Rc::clone(&limited);
        app.set_auth_token_provider(|_| async { Ok(Some("user-token".to_owned())) }.boxed_local());
        app.set_app_check_token_provider(move |request| {
            told.set(Some(request.limited_use));
            async { Ok(Some("check-token".to_owned())) }.boxed_local()
        });
        let options = AIOptions {
            use_limited_use_app_check_tokens: true,
            ..AIOptions::default()
        };
        let params = ModelParams {
            model: "gemini-x".to_owned(),
            ..ModelParams::default()
        };
        let model = get_generative_model(&get_ai(&app, options), params, plain()).unwrap();
        model.generate_content("hi", plain()).await.unwrap();
        app.set_automatic_data_collection_enabled(false);
        model.generate_content("hi", plain()).await.unwrap();
        limited.get()
    });
    assert_eq!(limited, Some(true));
    assert_eq!(
        sent[0].header("x-goog-api-key"),
        Some("demo-nsh-fake-api-key")
    );
    assert_eq!(sent[0].header("content-type"), Some("application/json"));
    assert_eq!(sent[0].header("authorization"), Some("Firebase user-token"));
    assert_eq!(sent[0].header("x-firebase-appcheck"), Some("check-token"));
    let app_id = Some("1:000000000000:web:demo-nsh");
    assert_eq!(sent[0].header("x-firebase-appid"), app_id);
    assert_eq!(sent[1].header("x-firebase-appid"), None);
}

#[test]
fn a_network_failure_and_a_slow_answer_keep_their_codes() {
    let mut slow = said("late");
    slow.delay = Duration::from_secs(5);
    let (codes, _) = run(vec![offline(), slow], || async {
        let model = gemini();
        let quick = RequestOptions {
            timeout: Some(Duration::from_millis(50)),
            ..RequestOptions::default()
        };
        [
            code_of(model.generate_content("hi", plain()).await),
            code_of(model.generate_content("hi", quick).await),
        ]
    });
    let codes = codes.map(Option::unwrap_or_default);
    assert_eq!(codes, ["core/network", "core/timeout"]);
}

#[test]
fn what_cannot_make_a_request_is_refused() {
    let refused = |model: &str, options: FirebaseOptions| {
        let params = ModelParams {
            model: model.to_owned(),
            ..ModelParams::default()
        };
        let ai = AI::google_ai(&demo_app_with(options));
        code_of(get_generative_model(&ai, params, plain()))
    };
    let demo = FirebaseOptions::demo;
    assert_eq!(refused("gemini-x", demo()), None);
    assert_eq!(refused("", demo()).as_deref(), Some("ai/no-model"));
}

#[test]
fn a_message_that_holds_nothing_or_mixes_answers_is_refused() {
    let (codes, sent) = run(Vec::new(), || async {
        let answer = Part::function_response(FunctionResponse {
            name: "f".to_owned(),
            ..FunctionResponse::default()
        });
        let mixed = vec![answer, Part::text("and a text")];
        let model = gemini();
        [
            code_of(model.generate_content(Vec::<Part>::new(), plain()).await),
            code_of(model.generate_content(mixed, plain()).await),
        ]
    });
    let codes = codes.map(Option::unwrap_or_default);
    assert_eq!(codes, ["ai/invalid-content", "ai/invalid-content"]);
    assert!(sent.is_empty());
}

fn short_of(history: &[Content]) -> Vec<String> {
    history
        .iter()
        .map(|content| {
            let parts = content.parts.iter().map(|part| match part {
                Part {
                    function_call: Some(_),
                    ..
                } => "functionCall",
                Part {
                    function_response: Some(_),
                    ..
                } => "functionResponse",
                part => part.text.as_deref().unwrap_or("?"),
            });
            let parts: Vec<&str> = parts.collect();
            let role = content.role.as_ref().map_or("?", Role::as_str);
            format!("{role}:{}", parts.join(","))
        })
        .collect()
}

#[test]
fn messages_go_in_order_with_the_history_and_a_failure_leaves_no_trace() {
    let replies = vec![said("1"), reply(500, &json!({})), said("3"), said("4")];
    let ((texts, failed, history), sent) = run(replies, || async {
        let chat = gemini().start_chat(Default::default()).unwrap();
        let first = chat.send_message("a", plain()).await.unwrap();
        let failed = code_of(chat.send_message("b", plain()).await);
        let (third, fourth) = futures_util::join!(
            chat.send_message("c", plain()),
            chat.send_message("d", plain())
        );
        let texts =
            [first, third.unwrap(), fourth.unwrap()].map(|response| response.text().unwrap());
        (texts, failed, short_of(&chat.get_history().await))
    });
    assert_eq!(texts, ["1", "3", "4"]);
    assert_eq!(failed.as_deref(), Some("ai/fetch-error"));
    assert_eq!(
        history,
        [
            "user:a", "model:1", "user:c", "model:3", "user:d", "model:4"
        ]
    );
    let counts: Vec<usize> = sent
        .iter()
        .map(|sent| list(&sent.body["contents"]).len())
        .collect();
    assert_eq!(counts, [1, 3, 3, 5]);
    assert_eq!(sent[2].body["contents"][1]["parts"][0]["text"], "1");
}

#[test]
fn every_history_is_judged_the_same() {
    for vector in list(&vectors("history")) {
        let params = json!({ "history": vector["history"] });
        let code = code_of(gemini().start_chat(read(&params)));
        assert_eq!(
            code.as_deref(),
            vector["code"].as_str(),
            "{}",
            name_of(vector)
        );
    }
}

fn weather() -> FunctionDeclaration {
    FunctionDeclaration {
        name: "weather".to_owned(),
        description: "the weather".to_owned(),
        function_reference: Some(FunctionReference::new(
            |args: Map<String, JsonValue>| async move {
                Ok(json!({ "city": args["city"], "warm": true }))
            },
        )),
        ..FunctionDeclaration::default()
    }
}

fn answer() -> FunctionDeclaration {
    FunctionDeclaration {
        name: "answer".to_owned(),
        description: "the answer".to_owned(),
        function_reference: Some(FunctionReference::new(|_| async { Ok(json!(42)) })),
        ..FunctionDeclaration::default()
    }
}

fn city() -> JsonValue {
    json!({ "functionCall": { "id": "1", "name": "weather", "args": { "city": "Oslo" } } })
}

fn model_calling(
    declarations: Vec<FunctionDeclaration>,
    options: RequestOptions,
) -> GenerativeModel {
    let params = ModelParams {
        model: "gemini-x".to_owned(),
        tools: Some(vec![Tool::function_declarations(declarations)]),
        ..ModelParams::default()
    };
    get_generative_model(&AI::google_ai(&demo_app()), params, options).unwrap()
}

#[test]
fn the_functions_answer_and_the_model_goes_on() {
    let asked = json!([city(), { "functionCall": { "name": "answer", "args": {} } }]);
    let replies = vec![reply(200, &candidate(asked.clone())), said("warm")];
    let (text, sent) = run(replies, || async {
        let model = model_calling(vec![weather(), answer()], plain());
        let response = model.generate_content("hi", plain()).await.unwrap();
        response.text().unwrap()
    });
    assert_eq!(text, "warm");
    let answered = json!([
        { "functionResponse": {
            "id": "1",
            "name": "weather",
            "response": { "city": "Oslo", "warm": true },
        } },
        { "functionResponse": { "name": "answer", "response": { "result": 42 } } },
    ]);
    let contents = json!([
        { "role": "user", "parts": [{ "text": "hi" }] },
        { "role": "model", "parts": asked },
        { "role": "function", "parts": answered },
    ]);
    assert_eq!(sent[1].body["contents"], contents);
    let tools = json!([{ "functionDeclarations": [
        { "name": "weather", "description": "the weather" },
        { "name": "answer", "description": "the answer" },
    ] }]);
    assert_eq!(sent[0].body["tools"], tools);
}

#[test]
fn a_chat_keeps_the_calls_it_answered() {
    let replies = vec![reply(200, &candidate(json!([city()]))), said("warm")];
    let (history, _) = run(replies, || async {
        let model = model_calling(vec![weather()], plain());
        let chat = model.start_chat(Default::default()).unwrap();
        chat.send_message("hi", plain()).await.unwrap();
        short_of(&chat.get_history().await)
    });
    let turns = [
        "user:hi",
        "model:functionCall",
        "function:functionResponse",
        "model:warm",
    ];
    assert_eq!(history, turns);
}

#[test]
fn a_template_chat_answers_calls() {
    let replies = vec![reply(200, &candidate(json!([city()]))), said("warm")];
    let (history, sent) = run(replies, || async {
        let schema = JsonSchema::object(&SchemaParams::default(), [], &[]).unwrap();
        let declared = TemplateFunctionDeclaration {
            name: "weather".to_owned(),
            parameters: Some(schema),
            function_reference: weather().function_reference,
        };
        let params = StartTemplateChatParams {
            template_id: "t1".to_owned(),
            tools: Some(vec![TemplateTool {
                function_declarations: vec![declared],
            }]),
            ..StartTemplateChatParams::default()
        };
        let ai = AI::google_ai(&demo_app());
        let model = get_template_generative_model(&ai, plain()).unwrap();
        let chat = model.start_chat(params).unwrap();
        chat.send_message("hi", plain()).await.unwrap();
        short_of(&chat.get_history().await)
    });
    let turns = [
        "user:hi",
        "model:functionCall",
        "function:functionResponse",
        "model:warm",
    ];
    assert_eq!(history, turns);
    assert_eq!(list(&sent[1].body["history"]).len(), 3);
}

#[test]
fn a_call_without_its_function_is_left_to_the_app() {
    let asked = json!([city(), { "functionCall": { "name": "manual", "args": {} } }]);
    let replies = vec![reply(200, &candidate(asked))];
    let (calls, sent) = run(replies, || async {
        let manual = FunctionDeclaration {
            name: "manual".to_owned(),
            ..FunctionDeclaration::default()
        };
        let model = model_calling(vec![weather(), manual], plain());
        let response = model.generate_content("hi", plain()).await.unwrap();
        response.function_calls().unwrap().len()
    });
    assert_eq!((calls, sent.len()), (2, 1));
}

#[test]
fn the_rounds_of_calls_end_at_their_limit() {
    let replies = (0..3)
        .map(|_| reply(200, &candidate(json!([city()]))))
        .collect();
    let (calls, sent) = run(replies, || async {
        let options = RequestOptions {
            max_sequential_function_calls: Some(2),
            ..RequestOptions::default()
        };
        let model = model_calling(vec![weather()], options);
        let response = model.generate_content("hi", plain()).await.unwrap();
        response.function_calls().unwrap().len()
    });
    assert_eq!((calls, sent.len()), (1, 3));
}

#[test]
fn a_function_that_fails_fails_the_call() {
    let asked = json!([{ "functionCall": { "name": "broken", "args": {} } }]);
    let (result, _) = run(vec![reply(200, &candidate(asked))], || async {
        let broken = FunctionDeclaration {
            name: "broken".to_owned(),
            function_reference: Some(FunctionReference::new(|_| async {
                Err(AIError::new("ai/error", "broken function"))
            })),
            ..FunctionDeclaration::default()
        };
        let model = model_calling(vec![broken], plain());
        let chat = model.start_chat(Default::default()).unwrap();
        let code = code_of(chat.send_message("hi", plain()).await);
        (code, chat.get_history().await.len())
    });
    assert_eq!(result, (Some("ai/error".to_owned()), 0));
}

#[test]
fn the_vertex_ai_names_reach_the_agent_platform() {
    let (_, sent) = run(vec![said("a"), said("b")], || async {
        for location in [None, Some("asia-east1")] {
            let ai = vertexai::get_vertex_ai(&demo_app(), location);
            let params = ModelParams {
                model: "gemini-x".to_owned(),
                ..ModelParams::default()
            };
            let model = get_generative_model(&ai, params, plain()).unwrap();
            model.generate_content("hi", plain()).await.unwrap();
        }
    });
    let path = "publishers/google/models/gemini-x:generateContent";
    assert!(
        sent[0]
            .url
            .ends_with(&format!("/locations/us-central1/{path}"))
    );
    assert!(
        sent[1]
            .url
            .ends_with(&format!("/locations/asia-east1/{path}"))
    );
}
