use std::{cell::RefCell, collections::BTreeMap, rc::Rc, time::Duration};

use nsh_core::prelude::{Owner, spawn, timer, try_os};
use nsh_firebase_core::{
    FirebaseError,
    error::{CANCELLED, NETWORK, UNAVAILABLE},
    stream::{Connection, SocketMessage, StreamEvent, StreamRequest},
};
use serde_json::{Map, Value as JsonValue, json};
use tokio::sync::{
    mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    oneshot,
};

use crate::{
    connector::Connector,
    wire::{Operation, ServerResponse, server_error},
};

const FIRST_DELAY: Duration = Duration::from_secs(600);
const LONGEST_DELAY: Duration = Duration::from_secs(30);
const MAX_ATTEMPTS: u32 = 10;

type Reply = Result<ServerResponse, FirebaseError>;
type Listener = Rc<dyn Fn(Reply)>;

#[derive(Clone, Copy)]
enum Kind {
    Subscribe,
    Execute,
    Resume,
    Cancel,
    Auth,
}

struct Frame {
    request_id: String,
    kind: Kind,
}

struct LiveQuery {
    operation: Rc<Operation>,
    listener: Listener,
}

struct Unary {
    key: u64,
    request_id: String,
    operation: Rc<Operation>,
    is_mutation: bool,
    reply: oneshot::Sender<Reply>,
}

#[derive(Default)]
struct State {
    link: Option<UnboundedSender<Frame>>,
    driving: bool,
    hung_up: bool,
    last_id: u64,
    queries: BTreeMap<String, LiveQuery>,
    unaries: Vec<Unary>,
}

impl State {
    fn new_id(&mut self, name: &str) -> String {
        self.last_id += 1;
        format!("{name}_{}", self.last_id)
    }

    fn is_idle(&self) -> bool {
        self.queries.is_empty() && self.unaries.is_empty()
    }

    fn hang_up(&mut self) {
        if self.link.take().is_some() {
            self.hung_up = true;
        }
    }

    fn close_when_idle(&mut self) {
        if self.is_idle() {
            self.hang_up();
        }
    }

    fn take_unaries(&mut self, is_taken: impl Fn(&Unary) -> bool) -> Vec<Unary> {
        let (taken, left) = std::mem::take(&mut self.unaries)
            .into_iter()
            .partition(is_taken);
        self.unaries = left;
        taken
    }
}

pub(crate) struct ConnectorStream {
    connector: Rc<Connector>,
    state: RefCell<State>,
}

enum Step {
    Event(Option<StreamEvent>),
    Frame(Option<Frame>),
}

struct PendingUnary {
    stream: Rc<ConnectorStream>,
    key: u64,
}

impl Drop for PendingUnary {
    fn drop(&mut self) {
        let mut state = self.stream.state.borrow_mut();
        state.unaries.retain(|unary| unary.key != self.key);
        state.close_when_idle();
    }
}

impl ConnectorStream {
    pub fn new(connector: &Rc<Connector>) -> Rc<Self> {
        Rc::new(Self {
            connector: Rc::clone(connector),
            state: RefCell::default(),
        })
    }

    pub fn is_connected(&self) -> bool {
        self.state.borrow().link.is_some()
    }

    pub fn subscribe(self: &Rc<Self>, operation: &Rc<Operation>, listener: Listener) -> String {
        let request_id = self.state.borrow_mut().new_id(&operation.name);
        let query = LiveQuery {
            operation: Rc::clone(operation),
            listener,
        };
        self.state
            .borrow_mut()
            .queries
            .insert(request_id.clone(), query);
        self.send(&request_id, Kind::Subscribe);
        request_id
    }

    pub fn unsubscribe(self: &Rc<Self>, request_id: &str) {
        let query = self.state.borrow_mut().queries.remove(request_id);
        if query.is_none() {
            return;
        }
        self.send(request_id, Kind::Cancel);
        self.execute_again(request_id);
        self.state.borrow_mut().close_when_idle();
    }

    pub async fn execute(self: &Rc<Self>, operation: &Rc<Operation>, is_mutation: bool) -> Reply {
        let (reply, answer) = oneshot::channel();
        let (key, request_id, kind) = {
            let mut state = self.state.borrow_mut();
            let live = state
                .queries
                .iter()
                .find(|(_, query)| !is_mutation && query.operation.id != operation.id)
                .map(|(request_id, _)| request_id.clone());
            let kind = if live.is_some() {
                Kind::Resume
            } else {
                Kind::Execute
            };
            let request_id = live.unwrap_or_else(|| state.new_id(&operation.name));
            state.last_id += 1;
            let key = state.last_id;
            state.unaries.push(Unary {
                key,
                request_id: request_id.clone(),
                operation: Rc::clone(operation),
                is_mutation,
                reply,
            });
            (key, request_id, kind)
        };
        let _pending = PendingUnary {
            stream: Rc::clone(self),
            key,
        };
        self.send(&request_id, kind);
        answer
            .await
            .unwrap_or_else(|_| Err(FirebaseError::new(CANCELLED, "the operation was cancelled")))
    }

    pub fn refresh_token(self: &Rc<Self>) {
        if !self.is_connected() {
            return;
        }
        let request_id = self.state.borrow_mut().new_id("auth");
        self.send(&request_id, Kind::Auth);
    }

    pub fn dispose(&self, error: &FirebaseError) {
        self.state.borrow_mut().hang_up();
        if error.code.is_empty() {
            self.fail_all(error);
        }
    }

    fn execute_again(self: &Rc<Self>, resumed: &str) {
        let request_id = {
            let mut state = self.state.borrow_mut();
            let Some(name) = state
                .unaries
                .iter()
                .find(|unary| unary.request_id == resumed)
                .map(|unary| unary.operation.name.clone())
            else {
                return;
            };
            let request_id = state.new_id(&name);
            for unary in &mut state.unaries {
                if unary.request_id == resumed {
                    unary.request_id.clone_from(&request_id);
                }
            }
            request_id
        };
        self.send(&request_id, Kind::Execute);
    }

    fn send(self: &Rc<Self>, request_id: &str, kind: Kind) {
        let state = self.state.borrow_mut();
        if let Some(link) = &state.link {
            let _ = link.send(Frame {
                request_id: request_id.to_owned(),
                kind,
            });
            return;
        }
        if state.driving || state.is_idle() {
            return;
        }
        drop(state);
        if try_os().is_none() {
            self.fail_all(&FirebaseError::new(
                UNAVAILABLE,
                "live queries need a running app",
            ));
            return;
        }
        self.state.borrow_mut().driving = true;
        let stream = Rc::clone(self);
        Owner::detached().run(|| spawn(async move { stream.drive().await }));
    }

    async fn drive(self: Rc<Self>) {
        let mut attempts = 0;
        self.state.borrow_mut().hung_up = false;
        while !self.is_idle() {
            let heard = self.connect().await;
            self.state.borrow_mut().link = None;
            self.fail_mutations();
            if self.is_idle() {
                break;
            }
            if heard {
                attempts = 0;
            }
            if std::mem::take(&mut self.state.borrow_mut().hung_up) {
                continue;
            }
            if attempts == MAX_ATTEMPTS {
                self.state.borrow_mut().driving = false;
                self.fail_all(&FirebaseError::new(
                    NETWORK,
                    "the Data Connect stream could not connect",
                ));
                return;
            }
            timer((FIRST_DELAY * 2_u32.pow(attempts)).min(LONGEST_DELAY)).await;
            attempts += 1;
        }
        self.state.borrow_mut().driving = false;
    }

    async fn connect(&self) -> bool {
        if self.connector.headers().await.is_err() {
            return false;
        }
        let user = self.connector.user();
        let request = StreamRequest::new("GET", &self.connector.stream_url());
        let mut connection = self.connector.transport.socket(request);
        loop {
            match connection.next().await {
                Some(StreamEvent::Opened { .. }) => break,
                Some(StreamEvent::Closed { .. } | StreamEvent::Failed(_)) | None => return false,
                Some(_) => {}
            }
        }
        let Some(frames) = self.link() else {
            return false;
        };
        let mut heard = false;
        self.converse(connection, frames, user, &mut heard).await;
        heard
    }

    fn link(&self) -> Option<UnboundedReceiver<Frame>> {
        let mut state = self.state.borrow_mut();
        if state.is_idle() {
            return None;
        }
        let (link, frames) = unbounded_channel();
        for request_id in state.queries.keys() {
            let _ = link.send(Frame {
                request_id: request_id.clone(),
                kind: Kind::Subscribe,
            });
        }
        for unary in &state.unaries {
            if !state.queries.contains_key(&unary.request_id) {
                let _ = link.send(Frame {
                    request_id: unary.request_id.clone(),
                    kind: Kind::Execute,
                });
            }
        }
        state.link = Some(link);
        Some(frames)
    }

    async fn converse(
        &self,
        mut connection: Connection,
        mut frames: UnboundedReceiver<Frame>,
        user: Option<String>,
        heard: &mut bool,
    ) {
        let hello = json!({ "name": self.connector.path() });
        if !self.write(&connection, hello, &user).await {
            return;
        }
        loop {
            let step = tokio::select! {
                event = connection.next() => Step::Event(event),
                frame = frames.recv() => Step::Frame(frame),
            };
            match step {
                Step::Event(Some(StreamEvent::Text(text))) => {
                    *heard = true;
                    self.receive(text.as_bytes());
                }
                Step::Event(Some(StreamEvent::Binary(bytes))) => {
                    *heard = true;
                    self.receive(&bytes);
                }
                Step::Event(Some(StreamEvent::Opened { .. } | StreamEvent::Chunk(_))) => {}
                Step::Frame(Some(frame)) => {
                    if let Some(body) = self.message(&frame)
                        && !self.write(&connection, body, &user).await
                    {
                        return;
                    }
                }
                Step::Event(_) | Step::Frame(None) => return,
            }
        }
    }

    async fn write(
        &self,
        connection: &Connection,
        mut body: JsonValue,
        user: &Option<String>,
    ) -> bool {
        let Ok(headers) = self.connector.headers().await else {
            return false;
        };
        if self.connector.user() != *user {
            self.state.borrow_mut().hung_up = true;
            return false;
        }
        body["headers"] = headers
            .into_iter()
            .map(|(name, value)| (name, JsonValue::from(value)))
            .collect::<Map<_, _>>()
            .into();
        connection.send(SocketMessage::Text(body.to_string()))
    }

    fn message(&self, frame: &Frame) -> Option<JsonValue> {
        let state = self.state.borrow();
        let id = &frame.request_id;
        let query = state.queries.get(id);
        let unary = state.unaries.iter().find(|unary| unary.request_id == *id);
        match frame.kind {
            Kind::Subscribe => {
                query.map(|query| json!({ "requestId": id, "subscribe": query.operation.body() }))
            }
            Kind::Execute => {
                unary.map(|unary| json!({ "requestId": id, "execute": unary.operation.body() }))
            }
            Kind::Resume => query
                .and(unary)
                .map(|_| json!({ "requestId": id, "resume": {} })),
            Kind::Cancel => Some(json!({ "requestId": id, "cancel": {} })),
            Kind::Auth => Some(json!({ "requestId": id, "cancel": {} })),
        }
    }

    fn receive(&self, bytes: &[u8]) {
        let Ok(body) = serde_json::from_slice::<JsonValue>(bytes) else {
            return;
        };
        let reply = body.get("result").unwrap_or(&body);
        let error = body.get("error").filter(|error| !error.is_null());
        let failure = error.map(|_| server_error(0, &body));
        let request_id = reply["requestId"]
            .as_str()
            .or_else(|| error.and_then(|error| error["requestId"].as_str()));
        let Some(request_id) = request_id else {
            if let Some(failure) = failure {
                self.dispose(&failure);
            }
            return;
        };
        let answer = match failure {
            Some(failure) => Err(failure),
            None => Ok(ServerResponse::read(reply)),
        };
        let unaries = self
            .state
            .borrow_mut()
            .take_unaries(|unary| unary.request_id == request_id);
        for unary in unaries {
            let _ = unary.reply.send(answer.clone());
        }
        let ended = if reply["cancelled"] == true {
            Some(FirebaseError::new(
                CANCELLED,
                "the server ended the subscription",
            ))
        } else {
            answer.as_ref().err().cloned()
        };
        let listener = {
            let mut state = self.state.borrow_mut();
            let listener = state
                .queries
                .get(request_id)
                .map(|query| Rc::clone(&query.listener));
            if ended.is_some() {
                state.queries.remove(request_id);
            }
            listener
        };
        if let Some(listener) = listener {
            listener(ended.map_or(answer, Err));
        }
        self.state.borrow_mut().close_when_idle();
    }

    fn is_idle(&self) -> bool {
        self.state.borrow().is_idle()
    }

    fn fail_mutations(&self) {
        let lost = self
            .state
            .borrow_mut()
            .take_unaries(|unary| unary.is_mutation);
        for unary in lost {
            let _ = unary.reply.send(Err(FirebaseError::new(
                NETWORK,
                "the connection was lost; the mutation may or may not have run",
            )));
        }
    }

    fn fail_all(&self, error: &FirebaseError) {
        let (unaries, queries) = {
            let mut state = self.state.borrow_mut();
            (
                std::mem::take(&mut state.unaries),
                std::mem::take(&mut state.queries),
            )
        };
        for unary in unaries {
            let _ = unary.reply.send(Err(error.clone()));
        }
        for query in queries.into_values() {
            (query.listener)(Err(error.clone()));
        }
    }
}
