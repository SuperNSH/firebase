use std::sync::Arc;

use nsh_core::element::engine_id;
use nsh_core::platform::HttpRequest;
use nsh_firebase_core::stream::{
    PlatformTransport, StreamEvent, StreamRequest, StreamTransport as _,
};
use tokio::sync::oneshot;

use crate::link::detached;
use crate::listener::{StreamSink, StreamTask, StreamTransport};

pub struct HttpStreams;

struct HttpTask(Option<oneshot::Sender<()>>);

impl StreamTask for HttpTask {
    fn cancel(self: Box<Self>) {
        drop(self.0);
    }
}

impl StreamTransport for HttpStreams {
    fn open(&self, request: HttpRequest, sink: Arc<dyn StreamSink>) -> Box<dyn StreamTask> {
        if engine_id().is_none() {
            sink.failed("a stream needs a running NSH app".to_owned());
            return Box::new(HttpTask(None));
        }
        let mut streamed = StreamRequest::new(&request.method, &request.url);
        streamed.headers = request.headers;
        let (kept, mut cancelled) = oneshot::channel();
        let mut connection = PlatformTransport.http(streamed);
        detached(async move {
            loop {
                let event = tokio::select! {
                    event = connection.next() => event,
                    _ = &mut cancelled => return,
                };
                match event {
                    Some(StreamEvent::Opened { status }) => sink.head(status),
                    Some(StreamEvent::Chunk(bytes)) => sink.data(bytes),
                    Some(StreamEvent::Failed(error)) => sink.failed(error.message),
                    Some(StreamEvent::Closed { .. }) | None => {
                        sink.end();
                        return;
                    }
                    Some(StreamEvent::Text(_) | StreamEvent::Binary(_)) => {}
                }
            }
        });
        Box::new(HttpTask(Some(kept)))
    }
}
