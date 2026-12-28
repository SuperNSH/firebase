use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{StreamExt, future::LocalBoxFuture, stream::FuturesUnordered};
use nsh_core::platform::HttpRequest;
use nsh_firebase_core::{
    FirebaseError,
    error::NETWORK,
    send_within,
    stream::{Connection, ConnectionDriver, SocketMessage, StreamEvent},
};
use serde_json::Value as Json;

use crate::link::detached;

const POLL_TIMEOUT: Duration = Duration::from_secs(70);
const DISCONNECT_TIMEOUT: Duration = Duration::from_secs(5);
// why: the official SDK keeps a poll's address within 2048 characters.
const MAX_SEGMENT: usize = 1_800;
const MAX_IN_FLIGHT: usize = 2;

static FORCED: AtomicBool = AtomicBool::new(false);
static SERIAL: AtomicU32 = AtomicU32::new(0);

pub(crate) fn force(long_polling: bool) {
    FORCED.store(long_polling, Ordering::Relaxed);
}

pub(crate) fn forced() -> bool {
    FORCED.load(Ordering::Relaxed)
}

pub(crate) fn connect(url: String) -> Connection {
    let (connection, driver) = Connection::pair();
    detached(run(url, driver));
    connection
}

#[derive(Debug, Default, PartialEq)]
struct Reply {
    commands: Vec<Vec<String>>,
    packets: Vec<(u64, Vec<Json>)>,
}

fn parse(body: &str) -> Reply {
    let mut reply = Reply::default();
    let mut rest = body;
    loop {
        let command = rest.find("pLPCommand(");
        let packet = rest.find("pRTLPCB(");
        match (command, packet) {
            (Some(at), other) if other.is_none_or(|other| at < other) => {
                rest = &rest[at + "pLPCommand(".len()..];
                let Some(end) = rest.find(')') else { break };
                let words = rest[..end]
                    .split(',')
                    .map(|word| word.trim().trim_matches(['\'', '"']).to_owned())
                    .collect();
                reply.commands.push(words);
                rest = &rest[end..];
            }
            (_, Some(at)) => {
                rest = &rest[at + "pRTLPCB(".len()..];
                let Some((number, data)) = rest.split_once(',') else {
                    break;
                };
                let Ok(number) = number.trim().parse() else {
                    continue;
                };
                let mut values = serde_json::Deserializer::from_str(data).into_iter::<Vec<Json>>();
                let Some(Ok(messages)) = values.next() else {
                    continue;
                };
                reply.packets.push((number, messages));
                rest = &data[values.byte_offset()..];
            }
            _ => break,
        }
    }
    reply
}

fn serial() -> u32 {
    SERIAL.fetch_add(1, Ordering::Relaxed) + 1
}

#[derive(Default)]
struct Outgoing {
    expected: usize,
    parts: String,
    segments: VecDeque<(u64, usize, String)>,
    next: u64,
}

impl Outgoing {
    fn frame(&mut self, frame: String) {
        if self.expected == 0 {
            match frame.parse() {
                Ok(count) => self.expected = count,
                Err(_) => self.message(&frame),
            }
            return;
        }
        self.parts.push_str(&frame);
        self.expected -= 1;
        if self.expected == 0 {
            let whole = std::mem::take(&mut self.parts);
            self.message(&whole);
        }
    }

    fn message(&mut self, message: &str) {
        let encoded = URL_SAFE_NO_PAD.encode(message);
        let total = encoded.len().div_ceil(MAX_SEGMENT);
        for index in 0..total {
            let start = index * MAX_SEGMENT;
            let end = encoded.len().min(start + MAX_SEGMENT);
            let segment = encoded[start..end].to_owned();
            self.segments.push_back((self.next, total, segment));
            self.next += 1;
        }
    }

    fn query(&mut self) -> String {
        self.segments
            .pop_front()
            .map_or_else(String::new, |(segment, total, data)| {
                format!("&seg0={segment}&ts0={total}&d0={data}")
            })
    }
}

#[derive(Default)]
struct Incoming {
    held: BTreeMap<u64, Vec<Json>>,
    next: u64,
}

impl Incoming {
    fn take(&mut self, packets: Vec<(u64, Vec<Json>)>) -> Vec<String> {
        for (number, messages) in packets {
            if number >= self.next {
                self.held.insert(number, messages);
            }
        }
        let mut ready = Vec::new();
        while let Some(messages) = self.held.remove(&self.next) {
            ready.extend(messages.iter().map(Json::to_string));
            self.next += 1;
        }
        ready
    }
}

async fn get(url: String, timeout: Duration) -> Result<String, FirebaseError> {
    let response = send_within(HttpRequest::get(url), timeout).await?;
    if !response.ok() {
        return Err(FirebaseError::new(
            NETWORK,
            format!("the long poll was answered {}", response.status()),
        ));
    }
    Ok(response.text())
}

type Poll = LocalBoxFuture<'static, Result<String, FirebaseError>>;

fn poll(url: String) -> Poll {
    Box::pin(get(url, POLL_TIMEOUT))
}

async fn run(url: String, mut driver: ConnectionDriver) {
    let first = serial();
    let start = format!("{url}&start=t&ser={first}&cb={first}");
    let mut outgoing = Outgoing::default();
    let mut incoming = Incoming::default();
    let mut session: Option<String> = None;
    let mut polls = FuturesUnordered::new();
    polls.push(poll(start));
    loop {
        if let Some(session) = &session {
            while polls.is_empty() || (polls.len() < MAX_IN_FLIGHT && !outgoing.segments.is_empty())
            {
                let data = outgoing.query();
                polls.push(poll(format!("{session}&ser={}{data}", serial())));
            }
        }
        tokio::select! {
            message = driver.next_message() => match message {
                Some(SocketMessage::Text(frame)) => outgoing.frame(frame),
                Some(SocketMessage::Binary(_)) => {}
                None => break,
            },
            Some(answer) = polls.next() => {
                let body = match answer {
                    Ok(body) => body,
                    Err(error) => {
                        driver.emit(StreamEvent::Failed(error));
                        break;
                    }
                };
                let reply = parse(&body);
                let mut closed = false;
                for command in &reply.commands {
                    match command.as_slice() {
                        [name, id, password, ..] if name == "start" => {
                            session = Some(format!("{url}&id={id}&pw={password}"));
                        }
                        [name, ..] if name == "close" => closed = true,
                        _ => {}
                    }
                }
                for message in incoming.take(reply.packets) {
                    driver.emit(StreamEvent::Text(message));
                }
                if closed || session.is_none() {
                    driver.fail(NETWORK, "the server closed the long poll");
                    break;
                }
            }
        }
    }
    if let Some(session) = session {
        let gone = format!("{session}&ser={}&dframe=t&disconn=t", serial());
        detached(async move {
            let _ = get(gone, DISCONNECT_TIMEOUT).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_reply_script_gives_its_commands_and_packets() {
        let body = "pLPCommand('start','7','secret');\n pRTLPCB(0,[{\"t\":\"c\",\"d\":\"pRTLPCB(\"}]);pLPCommand(\"close\")";
        let reply = parse(body);
        assert_eq!(
            reply.commands,
            [vec!["start", "7", "secret"], vec!["close"]]
        );
        assert_eq!(
            reply.packets,
            [(0, vec![json!({ "t": "c", "d": "pRTLPCB(" })])]
        );
        assert_eq!(parse("<!-- -->"), Reply::default());
    }

    #[test]
    fn packets_are_handed_on_in_order_and_once() {
        let mut incoming = Incoming::default();
        assert!(incoming.take(vec![(1, vec![json!("b")])]).is_empty());
        assert_eq!(
            incoming.take(vec![(0, vec![json!("a")])]),
            ["\"a\"", "\"b\""]
        );
        assert!(incoming.take(vec![(0, vec![json!("a")])]).is_empty());
    }

    #[test]
    fn frames_are_joined_and_cut_into_segments() {
        let mut outgoing = Outgoing::default();
        outgoing.frame("2".to_owned());
        outgoing.frame("x".repeat(MAX_SEGMENT));
        outgoing.frame("y".to_owned());
        let first = outgoing.query();
        let second = outgoing.query();
        assert!(first.starts_with("&seg0=0&ts0=2&d0="));
        assert!(second.starts_with("&seg0=1&ts0=2&d0="));
        let data: String = [first, second]
            .iter()
            .map(|query| query.split_once("d0=").unwrap().1.to_owned())
            .collect();
        let sent = URL_SAFE_NO_PAD.decode(data).unwrap();
        assert_eq!(sent, format!("{}y", "x".repeat(MAX_SEGMENT)).into_bytes());
        assert!(outgoing.query().is_empty());
    }
}
