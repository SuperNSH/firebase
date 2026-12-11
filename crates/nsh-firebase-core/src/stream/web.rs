use js_sys::{Function, Promise, Reflect, Uint8Array};
use tokio::sync::mpsc::unbounded_channel;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortController, BinaryType, CloseEvent, Event, Headers, MessageEvent,
    ReadableStreamDefaultReader, RequestInit, Response, WebSocket,
};

use super::{ConnectionDriver, SocketMessage, StreamEvent, StreamRequest, relay};
use crate::error::NETWORK;

const NORMAL_CLOSURE: u16 = 1000;
const SWITCHING_PROTOCOLS: u16 = 101;

pub(super) fn http(request: StreamRequest, mut driver: ConnectionDriver) {
    spawn_local(async move {
        let Ok(abort) = AbortController::new() else {
            driver.fail(NETWORK, "the page cannot stream");
            return;
        };
        let dropped = async { while driver.outgoing.recv().await.is_some() {} };
        let events = driver.events.clone();
        let result = tokio::select! {
            result = read_http(request, &abort, |event| { let _ = events.send(event); }) => result,
            () = dropped => {
                abort.abort();
                return;
            }
        };
        if result.is_err() {
            driver.fail(NETWORK, "the stream failed");
        }
    });
}

async fn read_http(
    request: StreamRequest,
    abort: &AbortController,
    emit: impl Fn(StreamEvent),
) -> Result<(), JsValue> {
    let headers = Headers::new()?;
    for (name, value) in &request.headers {
        headers.append(name, value)?;
    }
    let init = RequestInit::new();
    init.set_method(&request.method);
    init.set_headers(&headers);
    init.set_signal(Some(&abort.signal()));
    if !request.body.is_empty() {
        init.set_body(&Uint8Array::from(request.body.as_slice()));
    }
    let global = js_sys::global();
    let fetch: Function = Reflect::get(&global, &JsValue::from_str("fetch"))?.dyn_into()?;
    let pending: Promise = fetch
        .call2(&global, &JsValue::from_str(&request.url), &init)?
        .dyn_into()?;
    let response: Response = JsFuture::from(pending).await?.dyn_into()?;
    emit(StreamEvent::Opened {
        status: response.status(),
    });
    if let Some(body) = response.body() {
        let reader: ReadableStreamDefaultReader = body.get_reader().dyn_into()?;
        loop {
            let part = JsFuture::from(reader.read()).await?;
            if Reflect::get(&part, &JsValue::from_str("done"))?.is_truthy() {
                break;
            }
            let chunk: Uint8Array = Reflect::get(&part, &JsValue::from_str("value"))?.dyn_into()?;
            emit(StreamEvent::Chunk(chunk.to_vec()));
        }
    }
    emit(StreamEvent::Closed {
        code: NORMAL_CLOSURE,
        reason: String::new(),
    });
    Ok(())
}

pub(super) fn socket(request: StreamRequest, mut driver: ConnectionDriver) {
    let Ok(socket) = WebSocket::new(&request.url) else {
        driver.fail(NETWORK, "the socket could not open");
        return;
    };
    socket.set_binary_type(BinaryType::Arraybuffer);
    spawn_local(async move {
        let (opened, mut open) = unbounded_channel::<()>();
        let (ended, mut end) = unbounded_channel::<()>();
        let events = driver.events.clone();
        let on_open = Closure::<dyn FnMut(Event)>::new(move |_| {
            let _ = events.send(StreamEvent::Opened {
                status: SWITCHING_PROTOCOLS,
            });
            let _ = opened.send(());
        });
        let events = driver.events.clone();
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |message: MessageEvent| {
            let data = message.data();
            let event = match data.as_string() {
                Some(text) => StreamEvent::Text(text),
                None => StreamEvent::Binary(Uint8Array::new(&data).to_vec()),
            };
            let _ = events.send(event);
        });
        let events = driver.events.clone();
        let on_close = Closure::<dyn FnMut(CloseEvent)>::new(move |close: CloseEvent| {
            let _ = events.send(StreamEvent::Closed {
                code: close.code(),
                reason: crate::redact::redact(&close.reason()),
            });
            let _ = ended.send(());
        });
        socket.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        socket.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        let opened = async {
            let _ = open.recv().await;
        };
        let ended = async {
            let _ = end.recv().await;
        };
        relay(&mut driver, opened, ended, |message| {
            let sent = match message {
                SocketMessage::Text(text) => socket.send_with_str(&text),
                SocketMessage::Binary(bytes) => socket.send_with_u8_array(&bytes),
            };
            sent.is_ok()
        })
        .await;
        socket.set_onopen(None);
        socket.set_onmessage(None);
        socket.set_onclose(None);
        let _ = socket.close();
    });
}
