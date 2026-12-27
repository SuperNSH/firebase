use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt::Write as _,
    rc::Rc,
    time::Duration,
};

use nsh_core::prelude::{Owner, spawn, timer};
use nsh_firebase_core::{
    FirebaseError, random_bytes,
    stream::{PlatformTransport, StreamEvent, StreamRequest, StreamTransport},
};
use serde_json::{Value as JsonValue, json};
use tokio::sync::Notify;

use crate::{
    firestore::Firestore,
    wire::{UNAUTHENTICATED, UNAVAILABLE, encode_segment, error_for_response, invalid_response},
};

pub(crate) const CHANNEL_PATH: &str = "/google.firestore.v1.Firestore/Listen/channel";
const PROTOCOL_VERSION: &str = "8";
const CLIENT_VERSION: &str = "22";
const FORM: &str = "application/x-www-form-urlencoded";
const MIN_BACKOFF_MS: u64 = 1_000;
const MAX_BACKOFF_MS: u64 = 60_000;
const STALL: Duration = Duration::from_secs(90);

#[derive(Debug, Default)]
pub(crate) struct ChunkParser {
    buffer: String,
}

fn utf16_end(text: &str, units: usize) -> Option<usize> {
    let mut counted = 0;
    for (index, char) in text.char_indices() {
        if counted >= units {
            return Some(index);
        }
        counted += char.len_utf16();
    }
    (counted >= units).then_some(text.len())
}

impl ChunkParser {
    pub(crate) fn feed(&mut self, text: &str) -> Result<Vec<(i64, JsonValue)>, FirebaseError> {
        self.buffer.push_str(text);
        let mut arrays = Vec::new();
        loop {
            self.buffer = self.buffer.trim_start().to_owned();
            let Some(newline) = self.buffer.find('\n') else {
                return Ok(arrays);
            };
            let size = &self.buffer[..newline];
            if size.is_empty() || !size.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(invalid_response(
                    "the listen stream sent a chunk without a length",
                ));
            }
            let units: usize = size
                .parse()
                .map_err(|_| invalid_response("the listen stream sent a chunk that is too long"))?;
            let start = newline + 1;
            let Some(length) = utf16_end(&self.buffer[start..], units) else {
                return Ok(arrays);
            };
            let rest = self.buffer.split_off(start + length);
            let chunk = std::mem::replace(&mut self.buffer, rest);
            let parsed: JsonValue = serde_json::from_str(&chunk[start..])
                .map_err(|_| invalid_response("the listen stream sent a chunk that is not JSON"))?;
            let JsonValue::Array(items) = parsed else {
                return Err(invalid_response(
                    "the listen stream sent a chunk that is not an array",
                ));
            };
            for item in items {
                if let Some(id) = item[0].as_i64() {
                    arrays.push((id, item[1].clone()));
                }
            }
        }
    }
}

pub(crate) fn forward_body(messages: &[JsonValue], offset: usize) -> String {
    let mut body = format!("count={}&ofs={offset}", messages.len());
    for (index, message) in messages.iter().enumerate() {
        let data = encode_segment(&message.to_string());
        let _ = write!(body, "&req{index}___data__={data}");
    }
    body
}

pub(crate) trait ChannelHandler {
    fn message(&self, message: &JsonValue);
    fn restarted(&self);
    fn failed(&self);
    fn resume_token(&self, id: i64) -> Option<String>;
}

struct Session {
    sid: String,
    aid: Cell<i64>,
    rid: Cell<u64>,
    ofs: Cell<usize>,
    sent: RefCell<BTreeSet<i64>>,
    outbox: RefCell<VecDeque<(usize, Vec<JsonValue>)>>,
    sending: Cell<bool>,
    broken: Cell<bool>,
}

#[derive(Default)]
struct Utf8Decoder(Vec<u8>);

impl Utf8Decoder {
    fn push(&mut self, bytes: &[u8]) -> String {
        self.0.extend_from_slice(bytes);
        let valid = match std::str::from_utf8(&self.0) {
            Err(error) if error.error_len().is_none() => error.valid_up_to(),
            _ => self.0.len(),
        };
        let rest = self.0.split_off(valid);
        let text = String::from_utf8_lossy(&self.0).into_owned();
        self.0 = rest;
        text
    }
}

fn detached(work: impl Future<Output = ()> + 'static) {
    // why: NSH cancels a task with its component, and a listen channel outlives every component.
    Owner::detached().run(|| spawn(work));
}

async fn fetch(request: StreamRequest) -> Result<(u16, String), FirebaseError> {
    let mut connection = PlatformTransport.http(request);
    let mut status = 0;
    let mut body = Vec::new();
    while let Some(event) = connection.next().await {
        match event {
            StreamEvent::Opened { status: opened } => status = opened,
            StreamEvent::Chunk(bytes) => body.extend(bytes),
            StreamEvent::Failed(error) => return Err(error),
            StreamEvent::Closed { .. } => break,
            StreamEvent::Text(_) | StreamEvent::Binary(_) => {}
        }
    }
    Ok((status, String::from_utf8_lossy(&body).into_owned()))
}

fn is_success(status: u16) -> bool {
    (200..300).contains(&status)
}

fn random_rid() -> u64 {
    let mut bytes = [0; 4];
    random_bytes(&mut bytes);
    u64::from(u32::from_le_bytes(bytes) % 90_000) + 10_000
}

fn stopped() -> FirebaseError {
    FirebaseError::new(UNAVAILABLE, "the listen channel stopped")
}

pub(crate) struct ListenChannel {
    firestore: Firestore,
    handler: Box<dyn ChannelHandler>,
    targets: RefCell<BTreeMap<i64, JsonValue>>,
    session: RefCell<Option<Rc<Session>>>,
    closed: Cell<bool>,
    wake: Notify,
    attempts: Cell<u32>,
    force_refresh: Cell<bool>,
}

impl ListenChannel {
    pub(crate) fn open(firestore: Firestore, handler: Box<dyn ChannelHandler>) -> Rc<Self> {
        let channel = Rc::new(Self {
            firestore,
            handler,
            targets: RefCell::new(BTreeMap::new()),
            session: RefCell::new(None),
            closed: Cell::new(false),
            wake: Notify::new(),
            attempts: Cell::new(0),
            force_refresh: Cell::new(false),
        });
        detached(Rc::clone(&channel).run());
        channel
    }

    pub(crate) fn add(self: &Rc<Self>, id: i64, target: JsonValue) {
        self.targets.borrow_mut().insert(id, target);
        self.sync();
    }

    pub(crate) fn remove(self: &Rc<Self>, id: i64) {
        self.targets.borrow_mut().remove(&id);
        self.sync();
    }

    pub(crate) fn forget(&self, id: i64) {
        self.targets.borrow_mut().remove(&id);
        if let Some(session) = self.current() {
            session.sent.borrow_mut().remove(&id);
        }
    }

    pub(crate) fn relisten(self: &Rc<Self>, id: i64) {
        let Some(session) = self.current() else {
            return;
        };
        let target = self.targets.borrow().get(&id).cloned();
        let Some(target) = target else {
            return;
        };
        if !session.sent.borrow().contains(&id) {
            return;
        }
        let messages = vec![self.remove_message(id), self.add_message(id, &target)];
        self.send(&session, messages);
    }

    pub(crate) fn close(&self) {
        if self.closed.replace(true) {
            return;
        }
        self.wake.notify_waiters();
        let session = self.session.borrow_mut().take();
        if let Some(session) = session {
            self.terminate(&session);
        }
    }

    fn current(&self) -> Option<Rc<Session>> {
        let session = self.session.borrow().clone()?;
        (!session.broken.get()).then_some(session)
    }

    fn is_current(&self, session: &Rc<Session>) -> bool {
        self.current()
            .is_some_and(|known| Rc::ptr_eq(&known, session))
    }

    fn add_message(&self, id: i64, target: &JsonValue) -> JsonValue {
        let mut add_target = target.clone();
        add_target["targetId"] = json!(id);
        if let Some(token) = self.handler.resume_token(id) {
            add_target["resumeToken"] = json!(token);
        }
        json!({ "database": self.firestore.database_name(), "addTarget": add_target })
    }

    fn remove_message(&self, id: i64) -> JsonValue {
        json!({ "database": self.firestore.database_name(), "removeTarget": id })
    }

    fn url(&self, params: &[(&str, &str)]) -> String {
        let base = self.firestore.rest_base();
        let mut url = format!(
            "{}{CHANNEL_PATH}?database={}",
            base.trim_end_matches('/'),
            encode_segment(&self.firestore.database_name())
        );
        for (name, value) in params {
            let _ = write!(url, "&{name}={}", encode_segment(value));
        }
        let mut zx = [0; 6];
        random_bytes(&mut zx);
        url.push_str("&zx=");
        for byte in zx {
            let _ = write!(url, "{byte:02x}");
        }
        url.push_str("&t=1");
        url
    }

    fn sync(self: &Rc<Self>) {
        let Some(session) = self.current() else {
            return;
        };
        if self.closed.get() {
            return;
        }
        let targets = self.targets.borrow().clone();
        let gone: Vec<i64> = session
            .sent
            .borrow()
            .iter()
            .copied()
            .filter(|id| !targets.contains_key(id))
            .collect();
        let mut messages = Vec::new();
        for id in gone {
            session.sent.borrow_mut().remove(&id);
            messages.push(self.remove_message(id));
        }
        for (id, target) in &targets {
            if session.sent.borrow_mut().insert(*id) {
                messages.push(self.add_message(*id, target));
            }
        }
        if !messages.is_empty() {
            self.send(&session, messages);
        }
    }

    fn send(self: &Rc<Self>, session: &Rc<Session>, messages: Vec<JsonValue>) {
        let offset = session.ofs.get();
        session.ofs.set(offset + messages.len());
        session.outbox.borrow_mut().push_back((offset, messages));
        if session.sending.replace(true) {
            return;
        }
        detached(Rc::clone(self).drain(Rc::clone(session)));
    }

    async fn drain(self: Rc<Self>, session: Rc<Session>) {
        loop {
            let next = session.outbox.borrow_mut().pop_front();
            let Some((offset, messages)) = next else {
                break;
            };
            if !self.is_current(&session) {
                break;
            }
            let rid = session.rid.get();
            session.rid.set(rid + 1);
            let (rid, aid) = (rid.to_string(), session.aid.get().to_string());
            let params = [
                ("VER", PROTOCOL_VERSION),
                ("SID", session.sid.as_str()),
                ("RID", rid.as_str()),
                ("AID", aid.as_str()),
            ];
            let request = StreamRequest::new("POST", &self.url(&params))
                .header("Content-Type", FORM)
                .body(forward_body(&messages, offset));
            let accepted = fetch(request)
                .await
                .is_ok_and(|(status, _)| is_success(status));
            if !accepted {
                if self.is_current(&session) {
                    session.broken.set(true);
                    self.wake.notify_waiters();
                }
                break;
            }
        }
        session.sending.set(false);
    }

    fn terminate(&self, session: &Session) {
        let rid = session.rid.get().to_string();
        let params = [
            ("VER", PROTOCOL_VERSION),
            ("SID", session.sid.as_str()),
            ("RID", rid.as_str()),
            ("TYPE", "terminate"),
        ];
        let request = StreamRequest::new("GET", &self.url(&params));
        detached(async move {
            let _ = fetch(request).await;
        });
    }

    async fn run(self: Rc<Self>) {
        while !self.closed.get() {
            let Err(error) = self.connect().await else {
                continue;
            };
            if self.closed.get() {
                return;
            }
            *self.session.borrow_mut() = None;
            self.handler.restarted();
            self.handler.failed();
            if error.code == UNAUTHENTICATED && !self.force_refresh.get() {
                self.force_refresh.set(true);
                continue;
            }
            let attempt = self.attempts.get().saturating_add(1);
            self.attempts.set(attempt);
            let delay = MIN_BACKOFF_MS
                .saturating_mul(1 << attempt.saturating_sub(1).min(16))
                .min(MAX_BACKOFF_MS);
            tokio::select! {
                () = timer(Duration::from_millis(delay)) => {}
                () = self.wake.notified() => {}
            }
        }
    }

    async fn connect(self: &Rc<Self>) -> Result<(), FirebaseError> {
        let session = self.handshake().await?;
        if self.closed.get() {
            self.terminate(&session);
            return Ok(());
        }
        *self.session.borrow_mut() = Some(Rc::clone(&session));
        self.sync();
        while !self.closed.get() && self.is_current(&session) {
            self.poll(&session).await?;
        }
        if self.closed.get() {
            return Ok(());
        }
        Err(stopped())
    }

    async fn handshake(&self) -> Result<Rc<Session>, FirebaseError> {
        let targets = self.targets.borrow().clone();
        let messages: Vec<JsonValue> = targets
            .iter()
            .map(|(id, target)| self.add_message(*id, target))
            .collect();
        let rid = random_rid();
        let headers = self
            .firestore
            .listen_headers(self.force_refresh.get())
            .await?;
        self.force_refresh.set(false);
        let rid_text = rid.to_string();
        let params = [
            ("VER", PROTOCOL_VERSION),
            ("RID", rid_text.as_str()),
            ("CVER", CLIENT_VERSION),
        ];
        let lines: String = headers
            .iter()
            .map(|(name, value)| format!("{name}:{value}\r\n"))
            .collect();
        let body = format!(
            "headers={}&{}",
            encode_segment(&lines),
            forward_body(&messages, 0)
        );
        let mut request = StreamRequest::new("POST", &self.url(&params))
            .header("Content-Type", FORM)
            .body(body);
        for (name, value) in &headers {
            request = request.header(name, value);
        }
        let (status, text) = tokio::select! {
            fetched = fetch(request) => fetched?,
            () = self.wake.notified() => return Err(stopped()),
        };
        if !is_success(status) {
            return Err(error_for_response(status, &text));
        }
        let mut sid = None;
        let mut aid = 0;
        let mut data = Vec::new();
        for (id, payload) in ChunkParser::default().feed(&text)? {
            aid = aid.max(id);
            if payload[0] == "c"
                && let Some(found) = payload[1].as_str()
            {
                sid = Some(found.to_owned());
            } else {
                data.push(payload);
            }
        }
        let sid =
            sid.ok_or_else(|| invalid_response("the listen channel answered without a session"))?;
        let session = Rc::new(Session {
            sid,
            aid: Cell::new(aid),
            rid: Cell::new(rid + 1),
            ofs: Cell::new(messages.len()),
            sent: RefCell::new(targets.keys().copied().collect()),
            outbox: RefCell::new(VecDeque::new()),
            sending: Cell::new(false),
            broken: Cell::new(false),
        });
        for payload in &data {
            self.deliver(payload)?;
        }
        Ok(session)
    }

    fn deliver(&self, payload: &JsonValue) -> Result<(), FirebaseError> {
        let Some(items) = payload.as_array() else {
            return Ok(());
        };
        if payload[0] == "stop" || payload[0] == "close" {
            return Err(FirebaseError::new(
                UNAVAILABLE,
                "the server closed the listen channel",
            ));
        }
        for item in items.iter().filter(|item| item.is_object()) {
            if self.closed.get() {
                break;
            }
            self.handler.message(item);
        }
        Ok(())
    }

    async fn poll(&self, session: &Rc<Session>) -> Result<(), FirebaseError> {
        let aid = session.aid.get().to_string();
        let params = [
            ("VER", PROTOCOL_VERSION),
            ("RID", "rpc"),
            ("SID", session.sid.as_str()),
            ("AID", aid.as_str()),
            ("CI", "1"),
            ("TYPE", "xmlhttp"),
        ];
        let mut connection = PlatformTransport.http(StreamRequest::new("GET", &self.url(&params)));
        let mut parser = ChunkParser::default();
        let mut decoder = Utf8Decoder::default();
        let mut status = 0;
        let mut refused = Vec::new();
        loop {
            if self.closed.get() {
                return Ok(());
            }
            if !self.is_current(session) {
                return Err(stopped());
            }
            let event = tokio::select! {
                event = connection.next() => event,
                () = self.wake.notified() => continue,
                () = timer(STALL) => return Err(stopped()),
            };
            match event {
                None | Some(StreamEvent::Closed { .. }) => break,
                Some(StreamEvent::Failed(error)) => return Err(error),
                Some(StreamEvent::Opened { status: opened }) => status = opened,
                Some(StreamEvent::Chunk(bytes)) if !is_success(status) => refused.extend(bytes),
                Some(StreamEvent::Chunk(bytes)) => {
                    for (id, payload) in parser.feed(&decoder.push(&bytes))? {
                        if id <= session.aid.get() {
                            continue;
                        }
                        session.aid.set(id);
                        self.attempts.set(0);
                        if self.is_current(session) {
                            self.deliver(&payload)?;
                        }
                    }
                }
                Some(StreamEvent::Text(_) | StreamEvent::Binary(_)) => {}
            }
        }
        if !is_success(status) {
            let text = String::from_utf8_lossy(&refused);
            return Err(error_for_response(status, &text));
        }
        Ok(())
    }
}
