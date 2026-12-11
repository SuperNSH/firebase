use std::{pin::pin, time::Duration};

use futures_util::future::{Either, select};
use nsh_core::prelude::*;
use nsh_firebase_core::stream::{
    Connection, PlatformTransport, StreamEvent, StreamRequest, StreamTransport,
};

const LIMIT: Duration = Duration::from_secs(20);

#[module]
pub struct StreamProbe;

#[module]
impl StreamProbe {
    pub async fn http(url: String) -> String {
        first_event(PlatformTransport.http(StreamRequest::new("GET", &url))).await
    }

    pub async fn socket(url: String) -> String {
        first_event(PlatformTransport.socket(StreamRequest::new("GET", &url))).await
    }
}

async fn first_event(mut connection: Connection) -> String {
    let event = match select(pin!(connection.next()), timer(LIMIT)).await {
        Either::Left((event, _)) => event,
        Either::Right(_) => return "timeout".to_owned(),
    };
    match event {
        Some(StreamEvent::Opened { status }) => format!("opened {status}"),
        Some(StreamEvent::Failed(error)) => error.code,
        _ => "ended".to_owned(),
    }
}

#[native_module("stream-probe")]
fn native(registry: &mut Registry) {
    registry.module::<StreamProbe>();
}
