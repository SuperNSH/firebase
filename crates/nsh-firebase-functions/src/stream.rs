use std::{collections::VecDeque, future::Future, pin::pin, time::Duration};

use futures_util::future::{Either, select};
use nsh_core::prelude::{timer, try_os};
use nsh_firebase_core::stream::{Connection, StreamEvent};
use serde_json::Value as JsonValue;

use crate::{
    serializer::decode,
    wire::{DEADLINE_EXCEEDED, FunctionsError, INTERNAL, error_for_response, result_from_response},
};

pub(crate) async fn within<T>(
    limit: Duration,
    work: impl Future<Output = Result<T, FunctionsError>>,
) -> Result<T, FunctionsError> {
    if try_os().is_none() {
        return work.await;
    }
    match select(pin!(work), pin!(timer(limit))).await {
        Either::Left((result, _)) => result,
        Either::Right(_) => Err(FunctionsError::new(
            DEADLINE_EXCEEDED,
            "the function did not answer in time",
        )),
    }
}

#[derive(Debug, PartialEq)]
pub enum ParsedEvent {
    Message(JsonValue),
    Result(JsonValue),
}

#[derive(Default)]
pub struct StreamParser {
    rest: Vec<u8>,
    plain: String,
    is_event_stream: bool,
}

impl StreamParser {
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<ParsedEvent>, FunctionsError> {
        self.rest.extend_from_slice(bytes);
        let Some(end) = self.rest.iter().rposition(|byte| *byte == b'\n') else {
            return Ok(Vec::new());
        };
        let complete: Vec<u8> = self.rest.drain(..=end).collect();
        let mut events = Vec::new();
        for line in String::from_utf8_lossy(&complete).lines() {
            events.extend(self.read(line)?);
        }
        Ok(events)
    }

    pub fn end(mut self, status: u16) -> Result<JsonValue, FunctionsError> {
        for event in self.feed(b"\n")? {
            if let ParsedEvent::Result(result) = event {
                return Ok(result);
            }
        }
        if self.is_event_stream {
            return Err(FunctionsError::new(
                INTERNAL,
                "The stream ended without a result.",
            ));
        }
        result_from_response(status, &self.plain)
    }

    fn read(&mut self, line: &str) -> Result<Option<ParsedEvent>, FunctionsError> {
        let Some(data) = line.strip_prefix("data:") else {
            if !self.is_event_stream {
                self.plain.push_str(line);
            }
            return Ok(None);
        };
        self.is_event_stream = true;
        let Ok(event) = serde_json::from_str::<JsonValue>(data) else {
            return Ok(None);
        };
        if let Some(result) = event.get("result") {
            return Ok(Some(ParsedEvent::Result(decode(result)?)));
        }
        if let Some(message) = event.get("note") {
            return Ok(Some(ParsedEvent::Message(decode(message)?)));
        }
        if event.get("error").is_some() {
            return Err(error_for_response(0, Some(&event))
                .unwrap_or_else(|| FunctionsError::new(INTERNAL, "The stream failed.")));
        }
        Ok(None)
    }
}

pub struct CallableStream {
    connection: Connection,
    timeout: Duration,
    parser: StreamParser,
    status: u16,
    messages: VecDeque<JsonValue>,
    outcome: Option<Result<JsonValue, FunctionsError>>,
    reported: bool,
}

impl CallableStream {
    pub(crate) fn new(connection: Connection, timeout: Duration) -> Self {
        Self {
            connection,
            timeout,
            parser: StreamParser::default(),
            status: 0,
            messages: VecDeque::new(),
            outcome: None,
            reported: false,
        }
    }

    pub async fn next(&mut self) -> Option<Result<JsonValue, FunctionsError>> {
        loop {
            if let Some(message) = self.messages.pop_front() {
                return Some(Ok(message));
            }
            match &self.outcome {
                Some(Err(error)) if !self.reported => {
                    self.reported = true;
                    return Some(Err(error.clone()));
                }
                Some(_) => return None,
                None => self.advance().await,
            }
        }
    }

    pub async fn data(mut self) -> Result<JsonValue, FunctionsError> {
        loop {
            match self.outcome {
                Some(outcome) => return outcome,
                None => self.advance().await,
            }
        }
    }

    async fn advance(&mut self) {
        let connection = &mut self.connection;
        let event = within(self.timeout, async { Ok(connection.next().await) }).await;
        if let Err(error) = event.and_then(|event| self.take(event)) {
            self.outcome = Some(Err(error));
        }
    }

    fn take(&mut self, event: Option<StreamEvent>) -> Result<(), FunctionsError> {
        match event {
            Some(StreamEvent::Opened { status }) => self.status = status,
            Some(StreamEvent::Chunk(bytes)) => {
                for event in self.parser.feed(&bytes)? {
                    match event {
                        ParsedEvent::Message(message) => self.messages.push_back(message),
                        ParsedEvent::Result(result) => {
                            self.outcome = Some(Ok(result));
                            break;
                        }
                    }
                }
            }
            Some(StreamEvent::Failed(error)) => return Err(FunctionsError::new(INTERNAL, error.code)),
            Some(_) | None => {
                let parser = std::mem::take(&mut self.parser);
                self.outcome = Some(parser.end(self.status));
            }
        }
        Ok(())
    }
}
