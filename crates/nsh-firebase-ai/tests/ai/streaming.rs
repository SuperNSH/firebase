use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use nsh_firebase_ai::{
    AI, AIError, FunctionDeclaration, FunctionReference, GenerateContentStreamResult,
    GenerativeModel, ModelParams, RequestOptions, TemplateRequest, Tool, get_generative_model,
    get_template_generative_model,
};
use serde_json::{Value as JsonValue, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

use crate::support::{ai_of, candidate, code_of, demo_app, list, name_of, vectors};

struct Reply {
    status: u16,
    chunks: Vec<String>,
    holds: bool,
}

struct Request {
    head: String,
    body: JsonValue,
}

struct Server {
    url: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    async fn start(replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        tokio::spawn(async move {
            for reply in replies {
                let (mut stream, _) = listener.accept().await.unwrap();
                let request = read_request(&mut stream).await;
                seen.lock().unwrap().push(request);
                tokio::spawn(answer(stream, reply));
            }
        });
        Self { url, requests }
    }

    fn options(&self) -> RequestOptions {
        RequestOptions {
            base_url: Some(self.url.clone()),
            timeout: Some(Duration::from_secs(20)),
            ..RequestOptions::default()
        }
    }

    fn turns(&self) -> Vec<usize> {
        let requests = self.requests.lock().unwrap();
        let contents = requests
            .iter()
            .map(|request| list(&request.body["contents"]).len());
        contents.collect()
    }
}

async fn read_request(stream: &mut TcpStream) -> Request {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        head.push(stream.read_u8().await.unwrap());
    }
    let head = String::from_utf8(head).unwrap().to_ascii_lowercase();
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .map_or(0, |length| length.trim().parse().unwrap());
    let mut body = vec![0; length];
    stream.read_exact(&mut body).await.unwrap();
    Request {
        head,
        body: serde_json::from_slice(&body).unwrap(),
    }
}

async fn answer(mut stream: TcpStream, reply: Reply) {
    let head = format!(
        "HTTP/1.1 {} Scripted\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
        reply.status
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    for chunk in reply.chunks {
        let framed = format!("{:x}\r\n{chunk}\r\n", chunk.len());
        stream.write_all(framed.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    if reply.holds {
        let _ = stream.read_u8().await;
        return;
    }
    stream.write_all(b"0\r\n\r\n").await.unwrap();
}

fn event(message: &JsonValue) -> String {
    format!("data: {message}\r\n\r\n")
}

fn chunks(chunks: Vec<String>) -> Reply {
    Reply {
        status: 200,
        chunks,
        holds: false,
    }
}

fn said(texts: &[&str]) -> Reply {
    let messages = texts
        .iter()
        .map(|text| event(&candidate(json!([{ "text": text }]))));
    chunks(messages.collect())
}

fn calling() -> Reply {
    let call = json!([{ "functionCall": { "name": "weather", "args": {} } }]);
    chunks(vec![event(&candidate(call))])
}

fn params() -> ModelParams {
    ModelParams {
        model: "gemini-x".to_owned(),
        ..ModelParams::default()
    }
}

fn model_on(server: &Server) -> GenerativeModel {
    let ai = AI::google_ai(&demo_app());
    get_generative_model(&ai, params(), server.options()).unwrap()
}

async fn texts_of(stream: &GenerateContentStreamResult) -> (Vec<String>, Option<String>) {
    let mut texts = Vec::new();
    while let Some(chunk) = stream.next().await {
        match chunk.and_then(|chunk| chunk.text()) {
            Ok(text) => texts.push(text),
            Err(error) => return (texts, Some(error.code)),
        }
    }
    (texts, None)
}

fn plain() -> RequestOptions {
    RequestOptions::default()
}

#[tokio::test]
async fn every_event_stream_reads_the_same() {
    for vector in list(&vectors("sse")) {
        let name = name_of(vector);
        let events = list(&vector["chunks"])
            .iter()
            .map(|chunk| chunk.as_str().unwrap().to_owned());
        let server = Server::start(vec![chunks(events.collect())]).await;
        let model = get_generative_model(&ai_of(vector), params(), server.options()).unwrap();
        let stream = model.generate_content_stream("hi", plain()).await.unwrap();
        let (texts, code) = texts_of(&stream).await;
        assert_eq!(json!(texts), vector["texts"], "{name}");
        assert_eq!(code.as_deref(), vector["code"].as_str(), "{name}");
        let whole = stream.response().await;
        if code.is_some() {
            assert_eq!(code_of(whole), code, "{name}");
            continue;
        }
        let (whole, expected) = (whole.unwrap(), &vector["whole"]);
        if expected["code"].is_string() {
            assert_eq!(
                code_of(whole.text()).as_deref(),
                expected["code"].as_str(),
                "{name}"
            );
            continue;
        }
        assert_eq!(
            whole.text().unwrap(),
            expected["text"].as_str().unwrap(),
            "{name}"
        );
        let usage = whole.usage_metadata.as_ref();
        let total = usage.and_then(|usage| usage.total_token_count);
        assert_eq!(total, expected["totalTokenCount"].as_u64(), "{name}");
        let candidates = whole.candidates.unwrap_or_default();
        let content = candidates.first().and_then(|first| first.content.clone());
        let parts = content.unwrap_or_default().parts.into_iter();
        let signatures: Vec<String> = parts.filter_map(|part| part.thought_signature).collect();
        let expected = expected.get("signatures").cloned();
        assert_eq!(json!(signatures), expected.unwrap_or(json!([])), "{name}");
    }
}

#[tokio::test]
async fn the_request_of_a_stream_asks_for_events() {
    let server = Server::start(vec![said(&["a"]), said(&["b"])]).await;
    let model = model_on(&server);
    model.generate_content_stream("hi", plain()).await.unwrap();
    let ai = AI::google_ai(&demo_app());
    let template = get_template_generative_model(&ai, server.options()).unwrap();
    let request = TemplateRequest {
        template_id: "t1".to_owned(),
        ..TemplateRequest::default()
    };
    template
        .generate_content_stream(request, plain())
        .await
        .unwrap();
    let requests = server.requests.lock().unwrap();
    let base = "post /v1beta/projects/demo-nsh";
    for (request, path) in requests.iter().zip([
        "models/gemini-x:streamgeneratecontent?alt=sse",
        "templates/t1:templatestreamgeneratecontent?alt=sse",
    ]) {
        assert!(request.head.starts_with(&format!("{base}/{path} ")));
        assert!(
            request
                .head
                .contains("x-goog-api-key: demo-nsh-fake-api-key")
        );
    }
}

#[tokio::test]
async fn a_stream_the_service_refuses_fails() {
    let body = json!({ "error": { "message": "You exceeded your current Quota." } });
    let refusal = Reply {
        status: 429,
        chunks: vec![body.to_string()],
        holds: false,
    };
    let server = Server::start(vec![refusal]).await;
    let opened = model_on(&server)
        .generate_content_stream("hi", plain())
        .await;
    let Err(error) = opened else {
        panic!("the stream opened")
    };
    assert_eq!(error.code, "ai/fetch-error");
    assert_eq!(error.custom_error_data.unwrap().status, Some(429));
}

#[tokio::test]
async fn a_stream_that_stalls_times_out_after_what_it_sent() {
    let stalled = Reply {
        holds: true,
        ..said(&["a"])
    };
    let server = Server::start(vec![stalled]).await;
    let quick = RequestOptions {
        timeout: Some(Duration::from_millis(200)),
        ..RequestOptions::default()
    };
    let model = model_on(&server);
    let stream = model.generate_content_stream("hi", quick).await.unwrap();
    let (texts, code) = texts_of(&stream).await;
    assert_eq!(texts, ["a"]);
    assert_eq!(code.as_deref(), Some("core/timeout"));
}

#[tokio::test]
async fn a_server_that_is_not_there_is_a_network_failure() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let options = RequestOptions {
        base_url: Some(url),
        ..RequestOptions::default()
    };
    let ai = AI::google_ai(&demo_app());
    let model = get_generative_model(&ai, params(), options).unwrap();
    let opened = model.generate_content_stream("hi", plain()).await;
    assert_eq!(code_of(opened).as_deref(), Some("core/network"));
}

#[tokio::test]
async fn a_streamed_message_joins_the_history_when_it_ends() {
    let broken = chunks(vec![
        event(&candidate(json!([{ "text": "x" }]))),
        "data: {oops\n\n".to_owned(),
    ]);
    let blocked = chunks(vec![event(
        &json!({ "promptFeedback": { "blockReason": "SAFETY" } }),
    )]);
    let replies = vec![
        said(&["1", "2"]),
        broken,
        blocked,
        said(&["4"]),
        said(&["5"]),
    ];
    let server = Server::start(replies).await;
    let chat = model_on(&server).start_chat(Default::default()).unwrap();
    let mut codes = Vec::new();
    for message in ["a", "b", "c"] {
        let stream = chat.send_message_stream(message, plain()).await.unwrap();
        codes.push(texts_of(&stream).await.1);
    }
    assert_eq!(codes, [None, Some("ai/parse-failed".to_owned()), None]);
    let unread = chat.send_message_stream("d", plain()).await.unwrap();
    let last = chat.send_message_stream("e", plain()).await.unwrap();
    assert_eq!(unread.response().await.unwrap().text().unwrap(), "4");
    assert_eq!(last.response().await.unwrap().text().unwrap(), "5");
    assert_eq!(chat.get_history().await.len(), 6);
    assert_eq!(server.turns(), [1, 3, 3, 3, 5]);
}

#[tokio::test]
async fn a_stream_dropped_before_its_end_leaves_no_trace_in_the_history() {
    let server = Server::start(vec![said(&["1", "2"]), said(&["3"])]).await;
    let chat = model_on(&server).start_chat(Default::default()).unwrap();
    drop(chat.send_message_stream("a", plain()).await.unwrap());
    let next = chat.send_message_stream("b", plain()).await.unwrap();
    next.response().await.unwrap();
    assert_eq!(chat.get_history().await.len(), 2);
    assert_eq!(server.turns(), [1, 1]);
}

fn weather() -> Vec<Tool> {
    let called = |_| async { Ok::<_, AIError>(json!({ "warm": true })) };
    vec![Tool::function_declarations(vec![FunctionDeclaration {
        name: "weather".to_owned(),
        function_reference: Some(FunctionReference::new(called)),
        ..FunctionDeclaration::default()
    }])]
}

#[tokio::test]
async fn a_streaming_chat_answers_calls_and_a_single_stream_does_not() {
    let server = Server::start(vec![calling(), said(&["warm"]), calling()]).await;
    let params = ModelParams {
        tools: Some(weather()),
        ..params()
    };
    let ai = AI::google_ai(&demo_app());
    let model = get_generative_model(&ai, params, server.options()).unwrap();
    let chat = model.start_chat(Default::default()).unwrap();
    let answered = chat.send_message_stream("hi", plain()).await.unwrap();
    assert_eq!(texts_of(&answered).await.0, ["warm"]);
    assert_eq!(chat.get_history().await.len(), 4);
    let single = model.generate_content_stream("hi", plain()).await.unwrap();
    let whole = single.response().await.unwrap();
    assert_eq!(whole.function_calls().unwrap().len(), 1);
    assert_eq!(server.turns(), [1, 3, 1]);
}
