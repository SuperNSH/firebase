use std::{sync::Arc, time::Duration};

use nsh_firebase_core::{
    FirebaseError, FirebaseOptions, initialize_app,
    stream::{ScriptedTransport, StreamEvent},
};
use nsh_firebase_functions::{
    CallableStream, Functions, FunctionsError,
    serializer::{decode, encode},
    wire::{keeps_tokens_private, result_from_response},
};
use serde_json::{Value, json};

fn vectors(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn serializer() -> Value {
    vectors(include_str!(
        "../../../contract/engine-vectors/functions/serializer.json"
    ))
}

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().unwrap()
}

fn integer(text: &Value) -> Value {
    vectors(text.as_str().unwrap())
}

#[test]
fn wide_integers_are_wrapped_and_unwrapped() {
    let vectors = serializer();
    for vector in list(&vectors["encode"]) {
        let sent = encode(&json!({ "n": [integer(&vector["integer"])] }));
        assert_eq!(sent, json!({ "n": [vector["wire"]] }));
    }
    for vector in list(&vectors["decode"]) {
        let read = decode(&json!({ "n": [vector["wire"]] })).unwrap();
        assert_eq!(read, json!({ "n": [integer(&vector["integer"])] }));
    }
}

#[test]
fn an_integer_that_cannot_be_read_fails() {
    for wire in list(&serializer()["decodeFails"]) {
        assert_eq!(
            decode(&json!([wire])).unwrap_err().code,
            "functions/failed-to-parse-wrapped-number"
        );
    }
}

#[test]
fn everything_else_is_kept() {
    for value in list(&serializer()["unchanged"]) {
        assert_eq!(encode(value), *value);
        assert_eq!(decode(value).unwrap(), *value);
    }
}

fn shown(error: &FunctionsError) -> Value {
    json!({
        "code": error.code,
        "message": error.message,
        "details": error.details.as_deref().cloned().unwrap_or_default(),
    })
}

#[test]
fn errors_keep_their_code_message_and_details() {
    let errors = vectors(include_str!(
        "../../../contract/engine-vectors/functions/errors.json"
    ));
    for vector in list(&errors) {
        let body = match vector["body"].as_str() {
            Some(text) => text.to_owned(),
            None => vector["body"].to_string(),
        };
        let status = vector["status"].as_u64().unwrap() as u16;
        let error = result_from_response(status, &body).unwrap_err();
        let expected = json!({
            "code": vector["code"],
            "message": vector["message"],
            "details": vector["details"],
        });
        assert_eq!(shown(&error), expected);
    }
}

fn functions(name: &str) -> (Functions, Arc<ScriptedTransport>) {
    let transport = Arc::new(ScriptedTransport::new());
    let app = initialize_app(FirebaseOptions::demo(), name).unwrap();
    let functions = Functions::new(&app).with_stream_transport(transport.clone());
    (functions, transport)
}

async fn drain(mut stream: CallableStream) -> Value {
    let mut messages = Vec::new();
    let mut thrown = Value::Null;
    while let Some(message) = stream.next().await {
        match message {
            Ok(message) => messages.push(message),
            Err(error) => thrown = shown(&error),
        }
    }
    let mut drained = json!({ "messages": messages, "thrown": thrown });
    match stream.data().await {
        Ok(result) => drained["result"] = result,
        Err(error) => drained["error"] = shown(&error),
    }
    drained
}

#[tokio::test]
async fn streams_give_their_messages_and_their_end() {
    let (functions, transport) = functions("functions-wire-stream");
    let cases = vectors(include_str!(
        "../../../contract/engine-vectors/functions/stream.json"
    ));
    for case in list(&cases) {
        let stream = functions.stream("count", json!({ "to": 3 })).await.unwrap();
        let opened = transport.take().unwrap();
        opened.driver.emit(StreamEvent::Opened {
            status: case["status"].as_u64().unwrap() as u16,
        });
        for chunk in list(&case["chunks"]) {
            let bytes = chunk.as_str().unwrap().as_bytes();
            for byte in bytes.chunks(3) {
                opened.driver.emit(StreamEvent::Chunk(byte.to_vec()));
            }
        }
        opened.driver.emit(StreamEvent::Closed {
            code: 1000,
            reason: String::new(),
        });
        let mut expected = json!({
            "messages": case["messages"],
            "thrown": case["error"],
        });
        for end in ["result", "error"] {
            if let Some(value) = case.get(end) {
                expected[end] = value.clone();
            }
        }
        assert_eq!(drain(stream).await, expected, "{}", case["name"]);
    }
}

#[tokio::test]
async fn a_stream_asks_for_server_sent_events_and_ends_when_dropped() {
    let (functions, transport) = functions("functions-wire-request");
    let stream = functions.stream("count", json!({ "to": 3 })).await.unwrap();
    let opened = transport.take().unwrap();
    assert!(!opened.is_socket);
    assert_eq!(opened.request.method, "POST");
    assert_eq!(opened.request.url, functions.callable_url("count"));
    assert_eq!(opened.request.body, br#"{"data":{"to":3}}"#);
    let accept = ("Accept".to_owned(), "text/event-stream".to_owned());
    assert!(opened.request.headers.contains(&accept));
    assert_eq!(opened.request.idle_timeout, Some(Duration::from_secs(70)));
    drop(stream);
    assert!(opened.driver.is_dropped());
}

#[tokio::test]
async fn a_connection_that_fails_fails_the_stream_with_its_code() {
    let (functions, transport) = functions("functions-wire-failed");
    let stream = functions.stream("count", Value::Null).await.unwrap();
    let opened = transport.take().unwrap();
    let error = FirebaseError::new("core/network", "offline");
    opened.driver.emit(StreamEvent::Failed(error));
    assert_eq!(stream.data().await.unwrap_err().code, "core/network");
}

#[test]
fn tokens_stay_off_clear_connections_to_other_machines() {
    for (url, private) in [
        ("https://fn.test/f", true),
        ("http://127.0.0.1:15001/f", true),
        ("http://localhost", true),
        ("http://10.0.2.2:15001/f", true),
        ("http://lan.test/f", false),
        ("http://localhost.lan.test/f", false),
        ("ftp://127.0.0.1/f", false),
    ] {
        assert_eq!(keeps_tokens_private(url), private, "{url}");
    }
}
