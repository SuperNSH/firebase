use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use nsh_firebase_core::{FirebaseError, wire_gen::codes::database as codes};
use serde_json::{Map, Value as Json, json};

use crate::node::{Node, PRIORITY, Path, join_path, overlaps, parse_path};
use crate::query::{QueryParams, wire_id};

pub const WRITE_CANCELLED: &str = "database/write-cancelled";
const MAX_TRANSACTION_ATTEMPTS: u32 = 25;
const MAX_FRAME_COUNT_LENGTH: usize = 6;
const INFO: &str = ".info";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventType {
    Value,
    ChildAdded,
    ChildChanged,
    ChildMoved,
    ChildRemoved,
}

#[derive(Clone)]
pub(crate) struct EngineEvent {
    pub kind: EventType,
    pub key: Option<String>,
    pub node: Node,
    pub previous: Option<String>,
}

pub(crate) struct EngineListener {
    pub kind: EventType,
    pub event: Box<dyn Fn(&EngineEvent)>,
    pub cancel: Box<dyn Fn(FirebaseError)>,
    live: Cell<bool>,
}

impl EngineListener {
    pub(crate) fn new(
        kind: EventType,
        event: impl Fn(&EngineEvent) + 'static,
        cancel: impl Fn(FirebaseError) + 'static,
    ) -> Rc<Self> {
        Rc::new(Self {
            kind,
            event: Box::new(event),
            cancel: Box::new(cancel),
            live: Cell::new(false),
        })
    }
}

pub(crate) type Done = Box<dyn FnOnce(Result<(), FirebaseError>)>;
pub(crate) type GetDone = Box<dyn FnOnce(Result<Node, FirebaseError>)>;
pub(crate) type Update = Rc<dyn Fn(&Json) -> Result<Option<Json>, FirebaseError>>;
pub(crate) type TransactionDone = Box<dyn FnOnce(Result<(bool, Node), FirebaseError>)>;

pub(crate) enum Output {
    Send(Json),
    Connect,
    AppCheck,
    Drop {
        refresh_token: bool,
        stop: bool,
    },
    Host(String),
    Warn(String),
    Run(Box<dyn FnOnce()>),
    Compute {
        id: u64,
        update: Update,
        input: Json,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PutAction {
    Set,
    Merge,
}

impl PutAction {
    pub(crate) fn wire(self) -> &'static str {
        match self {
            Self::Set => "p",
            Self::Merge => "m",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DisconnectAction {
    Set,
    Merge,
    Cancel,
}

impl DisconnectAction {
    fn wire(self) -> &'static str {
        match self {
            Self::Set => "o",
            Self::Merge => "om",
            Self::Cancel => "oc",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SavedWrite {
    pub action: PutAction,
    pub path: String,
    pub data: Json,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SavedNode {
    pub path: String,
    pub id: String,
    pub data: Json,
}

type TargetKey = (Path, String);

fn default_key(path: &[String]) -> TargetKey {
    (path.to_vec(), "default".to_owned())
}

#[derive(Clone)]
struct View {
    node: Node,
    complete: bool,
}

struct Target {
    key: TargetKey,
    query: QueryParams,
    server: Option<Node>,
    view: View,
    listeners: Vec<Rc<EngineListener>>,
}

impl Target {
    fn path(&self) -> &[String] {
        &self.key.0
    }

    fn is_info(&self) -> bool {
        is_info(self.path())
    }

    fn own_listen(&self) -> TargetKey {
        if self.query.loads_everything() {
            default_key(self.path())
        } else {
            self.key.clone()
        }
    }
}

struct Listen {
    key: TargetKey,
    query: QueryParams,
    tag: Option<u64>,
    serial: u64,
}

impl Listen {
    fn body(&self) -> Map<String, Json> {
        let mut body = Map::new();
        body.insert("p".to_owned(), join_path(&self.key.0).into());
        if let Some(tag) = self.tag {
            body.insert("q".to_owned(), self.query.wire());
            body.insert("t".to_owned(), tag.into());
        }
        body
    }
}

struct Write {
    id: u64,
    path: Path,
    node: Node,
    visible: bool,
}

enum PutOwner {
    Write { paths: Vec<Path>, done: Done },
    Transaction,
}

struct Put {
    id: u64,
    action: PutAction,
    path: Path,
    data: Json,
    hash: Option<String>,
    sent: bool,
    owner: PutOwner,
}

struct Get {
    id: u64,
    path: Path,
    query: QueryParams,
    done: GetDone,
}

struct DisconnectPut {
    action: DisconnectAction,
    path: Path,
    data: Json,
    changes: Vec<(Path, Node)>,
    done: Done,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TransactionStatus {
    Computing,
    Ready,
    Sent,
}

struct Transaction {
    id: u64,
    path: Path,
    update: Update,
    done: TransactionDone,
    apply_locally: bool,
    status: TransactionStatus,
    overridden: bool,
    attempts: u32,
    write_id: u64,
    input: Node,
    output: Node,
    data: Json,
    listener: Rc<EngineListener>,
}

enum Reply {
    Auth(String),
    AppCheck,
    Listen(u64),
    Put(u64),
    Get(u64),
    Disconnect(DisconnectPut),
}

fn is_info(path: &[String]) -> bool {
    path.first().is_some_and(|part| part == INFO)
}

fn below(path: &[String], key: &str) -> Path {
    let mut path = path.to_vec();
    path.extend(parse_path(key));
    path
}

fn entries_of(json: &Json) -> Vec<(String, &Json)> {
    match json {
        Json::Object(entries) => entries
            .iter()
            .map(|(key, value)| (key.clone(), value))
            .collect(),
        Json::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, value)| (index.to_string(), value))
            .collect(),
        _ => Vec::new(),
    }
}

fn changes_of(path: &[String], json: &Json) -> Vec<(Path, Node)> {
    entries_of(json)
        .into_iter()
        .map(|(key, value)| (below(path, &key), Node::from_json(value)))
        .collect()
}

pub(crate) fn status_error(status: &str) -> FirebaseError {
    let (code, message, native) = match status {
        "permission_denied" => (
            codes::PERMISSION_DENIED,
            "the database rules refused this",
            true,
        ),
        "unavailable" => (codes::UNAVAILABLE, "the database is unavailable", true),
        "datastale" => (codes::DATA_STALE, "the data changed before the write", true),
        "disconnect" => (
            codes::DISCONNECTED,
            "the connection was lost before the write was confirmed",
            false,
        ),
        "maxretry" => (
            codes::MAX_RETRIES,
            "the transaction kept losing to other writes",
            false,
        ),
        "set" => (
            codes::OVERRIDDEN_BY_SET,
            "a later write replaced the transaction",
            false,
        ),
        "write_cancelled" => (
            WRITE_CANCELLED,
            "the app cancelled its waiting writes",
            false,
        ),
        _ => (
            codes::OPERATION_FAILED,
            "the database refused the operation",
            true,
        ),
    };
    let mut error = FirebaseError::new(code, message);
    error.native_code = native.then(|| status.to_owned());
    error
}

pub(crate) struct SyncEngine {
    pub connected: bool,
    pub remembers: bool,
    pub server_time_offset: i64,
    now: Box<dyn Fn() -> i64>,
    outputs: Vec<Output>,
    targets: Vec<Target>,
    listens: Vec<Listen>,
    saved: Vec<(TargetKey, Node)>,
    info: Node,
    writes: Vec<Write>,
    puts: Vec<Put>,
    gets: Vec<Get>,
    disconnect_puts: Vec<DisconnectPut>,
    disconnect_writes: Vec<(Path, Node)>,
    transactions: Vec<Transaction>,
    replies: HashMap<u64, Reply>,
    auth: Option<String>,
    app_check: Option<String>,
    requests: u64,
    last_id: u64,
    waiting_frames: u32,
    frames: String,
}

impl SyncEngine {
    pub(crate) fn new(now: impl Fn() -> i64 + 'static) -> Self {
        Self {
            connected: false,
            remembers: false,
            server_time_offset: 0,
            now: Box::new(now),
            outputs: Vec::new(),
            targets: Vec::new(),
            listens: Vec::new(),
            saved: Vec::new(),
            info: Node::from_json(&json!({ "connected": false, "serverTimeOffset": 0 })),
            writes: Vec::new(),
            puts: Vec::new(),
            gets: Vec::new(),
            disconnect_puts: Vec::new(),
            disconnect_writes: Vec::new(),
            transactions: Vec::new(),
            replies: HashMap::new(),
            auth: None,
            app_check: None,
            requests: 0,
            last_id: 0,
            waiting_frames: 0,
            frames: String::new(),
        }
    }

    pub(crate) fn take(&mut self) -> Vec<Output> {
        std::mem::take(&mut self.outputs)
    }

    pub(crate) fn connect(&mut self) {
        if !self.connected {
            self.outputs.push(Output::Connect);
        }
    }

    pub(crate) fn set_credentials(&mut self, auth: Option<String>, app_check: Option<String>) {
        self.auth = auth;
        self.app_check = app_check;
    }

    pub(crate) fn change_auth(&mut self, token: Option<String>) {
        if token == self.auth {
            return;
        }
        self.auth = token;
        if !self.connected {
            return;
        }
        if self.auth.is_some() {
            self.send_auth();
        } else {
            self.request("unauth", json!({}), None);
        }
    }

    pub(crate) fn change_app_check(&mut self, token: String) {
        self.app_check = Some(token);
        if self.connected {
            self.send_app_check();
        }
    }

    pub(crate) fn receive(&mut self, text: &str) {
        let counts_frames = self.waiting_frames == 0
            && !text.is_empty()
            && text.len() <= MAX_FRAME_COUNT_LENGTH
            && text.bytes().all(|byte| byte.is_ascii_digit());
        if counts_frames {
            self.waiting_frames = text.parse().unwrap_or_default();
            self.frames.clear();
            return;
        }
        self.frames.push_str(text);
        self.waiting_frames = self.waiting_frames.saturating_sub(1);
        if self.waiting_frames > 0 {
            return;
        }
        let whole = std::mem::take(&mut self.frames);
        let Ok(message) = serde_json::from_str::<Json>(&whole) else {
            self.drop_connection(false, false);
            return;
        };
        match message["t"].as_str() {
            Some("c") => self.control(&message["d"]),
            Some("d") => self.data(&message["d"]),
            _ => {}
        }
    }

    pub(crate) fn lost(&mut self) {
        let was_connected = std::mem::take(&mut self.connected);
        self.waiting_frames = 0;
        self.frames.clear();
        self.replies.clear();
        let (unsure, kept): (Vec<Put>, Vec<Put>) = std::mem::take(&mut self.puts)
            .into_iter()
            .partition(|put| put.sent && put.hash.is_some());
        self.puts = kept;
        for put in &mut self.puts {
            put.sent = false;
        }
        for put in unsure {
            self.put_done(put, "disconnect");
        }
        if !was_connected {
            return;
        }
        self.set_info("connected", false.into());
        for (path, node) in std::mem::take(&mut self.disconnect_writes) {
            self.override_transactions(&path);
            let node = node.resolve(&self.local(&path, |_| false), self.server_time());
            self.apply_server(&path, &node, None);
            self.refresh(&[path]);
        }
    }

    pub(crate) fn fail(&mut self, error: &FirebaseError) {
        for get in std::mem::take(&mut self.gets) {
            let error = error.clone();
            self.run(move || (get.done)(Err(error)));
        }
        for put in std::mem::take(&mut self.disconnect_puts) {
            self.finish(put.done, "unavailable");
        }
        self.cancel_writes("unavailable");
        let (info, refused): (Vec<Target>, Vec<Target>) = std::mem::take(&mut self.targets)
            .into_iter()
            .partition(Target::is_info);
        self.targets = info;
        for target in refused {
            self.cancel_target(target, error);
        }
        self.listens.clear();
    }

    pub(crate) fn add_listener(
        &mut self,
        path: &[String],
        query: &QueryParams,
        listener: &Rc<EngineListener>,
    ) {
        let key = (path.to_vec(), query.id());
        let index = match self.targets.iter().position(|target| target.key == key) {
            Some(index) => index,
            None => {
                let server = self.seed(&key);
                let view = self.overlay(path, server.as_ref(), query, |write| write.visible);
                self.targets.push(Target {
                    key,
                    query: query.clone(),
                    server,
                    view,
                    listeners: Vec::new(),
                });
                self.sync_listens();
                self.targets.len() - 1
            }
        };
        if is_info(path) {
            self.connect();
        }
        listener.live.set(true);
        let target = &mut self.targets[index];
        target.listeners.push(Rc::clone(listener));
        let View { node, complete } = target.view.clone();
        if listener.kind == EventType::ChildAdded {
            let mut previous = None;
            for (key, child) in query.sorted(&node) {
                self.emit(
                    listener,
                    EngineEvent {
                        kind: EventType::ChildAdded,
                        key: Some(key.clone()),
                        node: child,
                        previous: previous.replace(key),
                    },
                );
            }
        }
        if listener.kind == EventType::Value && complete {
            self.emit(listener, value_event(&node));
        }
    }

    pub(crate) fn remove_listener(
        &mut self,
        path: &[String],
        query: &QueryParams,
        listener: &Rc<EngineListener>,
    ) {
        listener.live.set(false);
        let id = query.id();
        let Some(index) = self
            .targets
            .iter()
            .position(|target| target.path() == path && target.key.1 == id)
        else {
            return;
        };
        let listeners = &mut self.targets[index].listeners;
        listeners.retain(|known| !Rc::ptr_eq(known, listener));
        if !listeners.is_empty() {
            return;
        }
        let target = self.targets.remove(index);
        self.keep(&target.key, target.server);
        self.sync_listens();
    }

    pub(crate) fn get(&mut self, path: &[String], query: &QueryParams, done: GetDone) -> u64 {
        self.last_id += 1;
        let id = self.last_id;
        if let Some(server) = self.complete_at(path, query) {
            let node = self
                .overlay(path, Some(&server), query, |write| write.visible)
                .node;
            self.run(move || done(Ok(node)));
            return id;
        }
        self.gets.push(Get {
            id,
            path: path.to_vec(),
            query: query.clone(),
            done,
        });
        if self.connected {
            self.send_get(id);
        }
        self.connect();
        id
    }

    pub(crate) fn abandon_get(&mut self, id: u64, error: FirebaseError) {
        let Some(index) = self.gets.iter().position(|get| get.id == id) else {
            return;
        };
        let get = self.gets.remove(index);
        let key = (get.path.clone(), get.query.id());
        let saved = self
            .remembers
            .then(|| {
                self.saved_node(&key)
                    .or_else(|| self.saved_above(&get.path))
            })
            .flatten();
        let answer = match saved {
            Some(saved) => Ok(self
                .overlay(&get.path, Some(&saved), &get.query, |write| write.visible)
                .node),
            None => Err(error),
        };
        self.run(move || (get.done)(answer));
    }

    pub(crate) fn set(&mut self, path: &[String], json: &Json, priority: &Json, done: Done) {
        let raw = Node::from_json_with(json, priority);
        let data = raw.to_json(true);
        self.write(PutAction::Set, path, data, vec![(path.to_vec(), raw)], done);
    }

    pub(crate) fn compare_and_set(
        &mut self,
        path: &[String],
        known: &Node,
        json: &Json,
        done: Done,
    ) {
        self.last_id += 1;
        self.put(Put {
            id: self.last_id,
            action: PutAction::Set,
            path: path.to_vec(),
            data: Node::from_json(json).to_json(true),
            hash: Some(known.hash().to_owned()),
            sent: false,
            owner: PutOwner::Write {
                paths: Vec::new(),
                done,
            },
        });
    }

    pub(crate) fn update(&mut self, path: &[String], values: &Json, done: Done) {
        let data = entries_of(values)
            .into_iter()
            .map(|(key, value)| (key, Node::from_json(value).to_json(true)))
            .collect();
        let changes = changes_of(path, values);
        self.write(PutAction::Merge, path, Json::Object(data), changes, done);
    }

    pub(crate) fn on_disconnect(
        &mut self,
        action: DisconnectAction,
        path: &[String],
        json: &Json,
        priority: &Json,
        done: Done,
    ) {
        let raw = Node::from_json_with(json, priority);
        let (data, changes) = match action {
            DisconnectAction::Set => (raw.to_json(true), vec![(path.to_vec(), raw)]),
            DisconnectAction::Merge => (json.clone(), changes_of(path, json)),
            DisconnectAction::Cancel => (Json::Null, vec![(path.to_vec(), raw)]),
        };
        let put = DisconnectPut {
            action,
            path: path.to_vec(),
            data,
            changes,
            done,
        };
        if self.connected {
            self.send_disconnect(put);
        } else {
            self.disconnect_puts.push(put);
            self.connect();
        }
    }

    pub(crate) fn transaction(
        &mut self,
        path: &[String],
        update: Update,
        apply_locally: bool,
        done: TransactionDone,
    ) {
        let listener = EngineListener::new(EventType::Value, |_| {}, |_| {});
        self.add_listener(path, &QueryParams::default(), &listener);
        self.last_id += 1;
        let id = self.last_id;
        self.transactions.push(Transaction {
            id,
            path: path.to_vec(),
            update,
            done,
            apply_locally,
            status: TransactionStatus::Computing,
            overridden: false,
            attempts: 0,
            write_id: 0,
            input: Node::empty(),
            output: Node::empty(),
            data: Json::Null,
            listener,
        });
        self.compute(id);
    }

    pub(crate) fn computed(&mut self, id: u64, output: Result<Option<Json>, FirebaseError>) {
        let Some(transaction) = self.transactions.iter().find(|known| known.id == id) else {
            return;
        };
        if transaction.overridden {
            self.end_transaction(id, Err(status_error("set")));
            return;
        }
        let (path, input, visible) = (
            transaction.path.clone(),
            transaction.input.clone(),
            transaction.apply_locally,
        );
        let json = match output {
            Ok(Some(json)) => json,
            Ok(None) => return self.end_transaction(id, Ok((false, input))),
            Err(error) => return self.end_transaction(id, Err(error)),
        };
        let raw = Node::from_json_with(&json, input.priority());
        self.last_id += 1;
        let write_id = self.last_id;
        let resolved = self.add_write(write_id, &path, &raw, visible);
        if let Some(transaction) = self.transaction_mut(id) {
            transaction.write_id = write_id;
            transaction.data = raw.to_json(true);
            transaction.status = TransactionStatus::Ready;
            transaction.output = resolved;
        }
        self.refresh(&[path]);
        self.pump_transactions();
    }

    pub(crate) fn cancel_writes(&mut self, status: &str) {
        for put in std::mem::take(&mut self.puts) {
            self.put_done(put, status);
        }
        let ids: Vec<u64> = self.transactions.iter().map(|known| known.id).collect();
        for id in ids {
            self.end_transaction(id, Err(status_error(status)));
        }
    }

    pub(crate) fn restore(&mut self, nodes: Vec<SavedNode>, writes: Vec<SavedWrite>) {
        for SavedNode { path, id, data } in nodes {
            let key = (parse_path(&path), id);
            self.saved.retain(|(known, _)| *known != key);
            self.saved.push((key, Node::from_json(&data)));
        }
        for index in 0..self.targets.len() {
            if self.targets[index].server.is_none() {
                let key = self.targets[index].key.clone();
                self.targets[index].server = self.seed(&key);
            }
        }
        for SavedWrite { action, path, data } in writes {
            let path = parse_path(&path);
            let changes = match action {
                PutAction::Set => vec![(path.clone(), Node::from_json(&data))],
                PutAction::Merge => changes_of(&path, &data),
            };
            self.write(action, &path, data, changes, Box::new(|_| {}));
        }
        self.refresh(&[Path::new()]);
    }

    pub(crate) fn forget_saved(&mut self) {
        self.saved.clear();
    }

    pub(crate) fn save(&mut self) -> (Vec<SavedNode>, Vec<SavedWrite>) {
        let known: Vec<(TargetKey, Option<Node>)> = self
            .targets
            .iter()
            .map(|target| (target.key.clone(), target.server.clone()))
            .collect();
        for (key, server) in known {
            self.keep(&key, server);
        }
        let nodes = self
            .saved
            .iter()
            .map(|((path, id), node)| SavedNode {
                path: join_path(path),
                id: id.clone(),
                data: node.to_json(true),
            })
            .collect();
        let writes = self
            .puts
            .iter()
            .filter(|put| put.hash.is_none())
            .map(|put| SavedWrite {
                action: put.action,
                path: join_path(&put.path),
                data: put.data.clone(),
            })
            .collect();
        (nodes, writes)
    }

    fn run(&mut self, run: impl FnOnce() + 'static) {
        self.outputs.push(Output::Run(Box::new(run)));
    }

    fn drop_connection(&mut self, refresh_token: bool, stop: bool) {
        self.outputs.push(Output::Drop {
            refresh_token,
            stop,
        });
    }

    fn finish(&mut self, done: Done, status: &str) {
        let result = match status {
            "ok" => Ok(()),
            status => Err(status_error(status)),
        };
        self.run(move || done(result));
    }

    fn server_time(&self) -> i64 {
        (self.now)() + self.server_time_offset
    }

    fn request(&mut self, action: &str, body: Json, reply: Option<Reply>) {
        self.requests += 1;
        if let Some(reply) = reply {
            self.replies.insert(self.requests, reply);
        }
        self.outputs.push(Output::Send(
            json!({ "t": "d", "d": { "r": self.requests, "a": action, "b": body } }),
        ));
    }

    fn control(&mut self, message: &Json) {
        let body = &message["d"];
        match message["t"].as_str() {
            Some("h") if body.is_object() => self.handshake(body),
            Some("r") => {
                if let Some(host) = body.as_str() {
                    self.outputs.push(Output::Host(host.to_owned()));
                    self.drop_connection(false, false);
                }
            }
            Some("s") => {
                let text = "the server closed this client's connection for good";
                self.outputs.push(Output::Warn(text.to_owned()));
                self.drop_connection(false, true);
            }
            Some("e") => {
                let text = "the server reported a connection error";
                self.outputs.push(Output::Warn(text.to_owned()));
            }
            _ => {}
        }
    }

    fn handshake(&mut self, body: &Json) {
        if let Some(at) = body["ts"].as_f64() {
            self.server_time_offset = at as i64 - (self.now)();
        }
        if let Some(host) = body["h"].as_str() {
            self.outputs.push(Output::Host(host.to_owned()));
        }
        self.connected = true;
        self.send_auth();
        self.send_app_check();
        let listens: Vec<TargetKey> = self.listens.iter().map(|known| known.key.clone()).collect();
        for key in listens {
            self.send_listen(&key);
        }
        let puts: Vec<u64> = self.puts.iter().map(|put| put.id).collect();
        for id in puts {
            self.send_put(id);
        }
        let gets: Vec<u64> = self.gets.iter().map(|get| get.id).collect();
        for id in gets {
            self.send_get(id);
        }
        for put in std::mem::take(&mut self.disconnect_puts) {
            self.send_disconnect(put);
        }
        self.set_info("serverTimeOffset", self.server_time_offset.into());
        self.set_info("connected", true.into());
    }

    fn send_auth(&mut self) {
        if let Some(token) = self.auth.clone() {
            let body = json!({ "cred": token });
            self.request("auth", body, Some(Reply::Auth(token)));
        }
    }

    fn send_app_check(&mut self) {
        if let Some(token) = &self.app_check {
            let body = json!({ "token": token });
            self.request("appcheck", body, Some(Reply::AppCheck));
        }
    }

    fn data(&mut self, message: &Json) {
        let body = &message["b"];
        if let Some(request) = message["r"].as_u64() {
            if let Some(reply) = self.replies.remove(&request) {
                self.replied(reply, body["s"].as_str().unwrap_or("unknown"), &body["d"]);
            }
            return;
        }
        let path = parse_path(body["p"].as_str().unwrap_or_default());
        let tag = body["t"].as_u64();
        match message["a"].as_str() {
            Some("d") => {
                self.apply_server(&path, &Node::from_json(&body["d"]), tag);
                self.refresh(&[path]);
            }
            Some("m") => {
                let changes = changes_of(&path, &body["d"]);
                for (at, node) in &changes {
                    self.apply_server(at, node, tag);
                }
                let paths: Vec<Path> = changes.into_iter().map(|(at, _)| at).collect();
                self.refresh(&paths);
            }
            Some("c") => {
                let ids = match &body["q"] {
                    Json::Array(wires) if !wires.is_empty() => wires.iter().map(wire_id).collect(),
                    wire => vec![wire_id(wire)],
                };
                for id in ids {
                    self.revoke(&(path.clone(), id), &status_error("permission_denied"));
                }
            }
            Some("ac") => self.drop_connection(true, false),
            Some("apc") => self.outputs.push(Output::AppCheck),
            _ => {}
        }
    }

    fn replied(&mut self, reply: Reply, status: &str, body: &Json) {
        match reply {
            Reply::Auth(token) => {
                if status != "ok" && self.auth.as_ref() == Some(&token) {
                    self.drop_connection(true, false);
                }
            }
            Reply::AppCheck => {
                if status != "ok" {
                    let text = "the database refused the App Check token";
                    self.outputs.push(Output::Warn(text.to_owned()));
                }
            }
            Reply::Listen(serial) => self.listen_replied(serial, status, body),
            Reply::Put(id) => {
                if let Some(index) = self.puts.iter().position(|put| put.id == id) {
                    let put = self.puts.remove(index);
                    self.put_done(put, status);
                }
            }
            Reply::Get(id) => {
                if let Some(index) = self.gets.iter().position(|get| get.id == id) {
                    let get = self.gets.remove(index);
                    let answer = match status {
                        "ok" => Ok(get.query.select(&Node::from_json(body))),
                        status => Err(status_error(status)),
                    };
                    self.run(move || (get.done)(answer));
                }
            }
            Reply::Disconnect(put) => self.disconnect_replied(put, status),
        }
    }

    fn listen_replied(&mut self, serial: u64, status: &str, body: &Json) {
        let Some(listen) = self.listens.iter().find(|known| known.serial == serial) else {
            return;
        };
        let key = listen.key.clone();
        if status != "ok" {
            self.revoke(&key, &status_error(status));
            return;
        }
        let warnings = body["w"].as_array();
        if warnings.is_some_and(|warnings| warnings.iter().any(|warning| warning == "no_index")) {
            self.outputs.push(Output::Warn(format!(
                "add \".indexOn\" at {} to the rules: the query downloads everything",
                join_path(&key.0)
            )));
        }
        let whole = self.whole_paths();
        for target in &mut self.targets {
            if target.server.is_none() && source_of(target, &whole) == key {
                target.server = Some(Node::empty());
            }
        }
        self.refresh(&[key.0]);
    }

    fn disconnect_replied(&mut self, put: DisconnectPut, status: &str) {
        if status == "ok" {
            self.disconnect_writes.retain(|(path, _)| {
                !put.changes
                    .iter()
                    .any(|(changed, _)| path.starts_with(changed))
            });
            if put.action != DisconnectAction::Cancel {
                self.disconnect_writes.extend(put.changes);
            }
        }
        self.finish(put.done, status);
    }

    fn send_listen(&mut self, key: &TargetKey) {
        let whole = self.whole_paths();
        let server = self
            .targets
            .iter()
            .filter(|target| listen_key(target, &whole).as_ref() == Some(key))
            .find_map(|target| target.server.clone())
            .unwrap_or_else(Node::empty);
        let Some(listen) = self.listens.iter().find(|known| known.key == *key) else {
            return;
        };
        let mut body = listen.body();
        body.insert("h".to_owned(), server.hash().into());
        let reply = Reply::Listen(listen.serial);
        self.request("q", Json::Object(body), Some(reply));
    }

    fn send_put(&mut self, id: u64) {
        let Some(put) = self.puts.iter_mut().find(|put| put.id == id) else {
            return;
        };
        put.sent = true;
        let mut body = json!({ "p": join_path(&put.path), "d": put.data });
        if let Some(hash) = &put.hash {
            body["h"] = hash.as_str().into();
        }
        let action = put.action.wire();
        self.request(action, body, Some(Reply::Put(id)));
    }

    fn send_get(&mut self, id: u64) {
        if let Some(get) = self.gets.iter().find(|get| get.id == id) {
            let body = json!({ "p": join_path(&get.path), "q": get.query.wire() });
            self.request("g", body, Some(Reply::Get(id)));
        }
    }

    fn send_disconnect(&mut self, put: DisconnectPut) {
        let body = json!({ "p": join_path(&put.path), "d": put.data });
        let action = put.action.wire();
        self.request(action, body, Some(Reply::Disconnect(put)));
    }

    fn set_info(&mut self, key: &str, value: Json) {
        self.info = self.info.with(&[key.to_owned()], Node::from_json(&value));
        for target in &mut self.targets {
            if target.is_info() {
                target.server = Some(self.info.at(&target.key.0[1..]));
            }
        }
        self.refresh(&[vec![INFO.to_owned(), key.to_owned()]]);
    }

    fn whole_paths(&self) -> Vec<Path> {
        self.targets
            .iter()
            .filter(|target| target.query.loads_everything() && !target.is_info())
            .map(|target| target.key.0.clone())
            .collect()
    }

    fn sync_listens(&mut self) {
        let whole = self.whole_paths();
        let mut wanted: Vec<(TargetKey, QueryParams)> = Vec::new();
        for target in self.targets.iter().filter(|target| !target.is_info()) {
            if let Some(key) = listen_key(target, &whole)
                && wanted.iter().all(|(known, _)| *known != key)
            {
                wanted.push((key, target.query.clone()));
            }
        }
        for (key, query) in &wanted {
            if self.listens.iter().any(|known| known.key == *key) {
                continue;
            }
            self.last_id += 1;
            let serial = self.last_id;
            self.listens.push(Listen {
                key: key.clone(),
                query: query.clone(),
                tag: (!query.loads_everything()).then_some(serial),
                serial,
            });
            if self.connected {
                self.send_listen(key);
            }
            self.connect();
        }
        let (kept, ended): (Vec<Listen>, Vec<Listen>) = std::mem::take(&mut self.listens)
            .into_iter()
            .partition(|known| wanted.iter().any(|(key, _)| *key == known.key));
        self.listens = kept;
        for listen in ended {
            if self.connected {
                self.request("n", Json::Object(listen.body()), None);
            }
        }
    }

    fn revoke(&mut self, key: &TargetKey, error: &FirebaseError) {
        if self.listens.iter().all(|known| known.key != *key) {
            return;
        }
        let whole = self.whole_paths();
        let (refused, kept): (Vec<Target>, Vec<Target>) = std::mem::take(&mut self.targets)
            .into_iter()
            .partition(|target| {
                !target.is_info() && listen_key(target, &whole).as_ref() == Some(key)
            });
        self.targets = kept;
        for target in refused {
            self.cancel_target(target, error);
        }
        self.listens.retain(|known| known.key != *key);
        self.sync_listens();
    }

    fn cancel_target(&mut self, target: Target, error: &FirebaseError) {
        self.saved.retain(|(known, _)| *known != target.key);
        for listener in target.listeners {
            listener.live.set(false);
            let error = error.clone();
            self.run(move || (listener.cancel)(error));
        }
    }

    fn keep(&mut self, key: &TargetKey, server: Option<Node>) {
        let Some(server) = server else { return };
        if !self.remembers || is_info(&key.0) {
            return;
        }
        self.saved.retain(|(known, _)| known != key);
        self.saved.push((key.clone(), server));
    }

    fn saved_node(&self, key: &TargetKey) -> Option<Node> {
        self.saved
            .iter()
            .find(|(known, _)| known == key)
            .map(|(_, node)| node.clone())
    }

    fn saved_above(&self, path: &[String]) -> Option<Node> {
        (0..=path.len()).rev().find_map(|length| {
            let saved = self.saved_node(&default_key(&path[..length]))?;
            Some(saved.at(&path[length..]))
        })
    }

    fn seed(&self, key: &TargetKey) -> Option<Node> {
        let path = &key.0;
        if is_info(path) {
            return Some(self.info.at(&path[1..]));
        }
        self.whole_at(path).or_else(|| {
            self.remembers
                .then(|| self.saved_node(key).or_else(|| self.saved_above(path)))
                .flatten()
        })
    }

    fn whole_at(&self, path: &[String]) -> Option<Node> {
        self.targets
            .iter()
            .filter(|target| target.query.loads_everything() && path.starts_with(target.path()))
            .find_map(|target| Some(target.server.as_ref()?.at(&path[target.path().len()..])))
    }

    fn complete_at(&self, path: &[String], query: &QueryParams) -> Option<Node> {
        if is_info(path) {
            return Some(self.info.at(&path[1..]));
        }
        let id = query.id();
        self.targets
            .iter()
            .find(|target| target.path() == path && target.key.1 == id)
            .and_then(|target| target.server.clone())
            .or_else(|| self.whole_at(path))
    }

    fn local(&self, path: &[String], skip: impl Fn(&Write) -> bool) -> Node {
        let server = self.whole_at(path).unwrap_or_else(Node::empty);
        let query = QueryParams::default();
        self.overlay(path, Some(&server), &query, |write| !skip(write))
            .node
    }

    fn overlay(
        &self,
        path: &[String],
        server: Option<&Node>,
        query: &QueryParams,
        counts: impl Fn(&Write) -> bool,
    ) -> View {
        let mut node = server.cloned().unwrap_or_else(Node::empty);
        let mut complete = server.is_some();
        let mut known: HashSet<&str> = HashSet::new();
        for write in self.writes.iter().filter(|write| counts(write)) {
            if path.starts_with(&write.path) {
                node = write.node.at(&path[write.path.len()..]);
                complete = true;
            } else if write.path.starts_with(path) {
                let inside = &write.path[path.len()..];
                let first = inside[0].as_str();
                if inside.len() == 1 && first != PRIORITY {
                    known.insert(first);
                }
                if complete || known.contains(first) {
                    node = node.with(inside, write.node.clone());
                }
            }
        }
        View {
            node: query.select(&node),
            complete,
        }
    }

    fn apply_server(&mut self, path: &[String], node: &Node, tag: Option<u64>) {
        let tags: HashMap<&TargetKey, u64> = self
            .listens
            .iter()
            .filter_map(|known| Some((&known.key, known.tag?)))
            .collect();
        for target in &mut self.targets {
            if is_info(&target.key.0) || tags.get(&target.key).copied() != tag {
                continue;
            }
            let at = &target.key.0;
            if at.starts_with(path) {
                target.server = Some(node.at(&at[path.len()..]));
            } else if path.starts_with(at)
                && let Some(server) = &target.server
            {
                target.server = Some(server.with(&path[at.len()..], node.clone()));
            }
        }
    }

    fn refresh(&mut self, paths: &[Path]) {
        for index in 0..self.targets.len() {
            let target = &self.targets[index];
            if !paths.iter().any(|path| overlaps(path, target.path())) {
                continue;
            }
            let after = self.overlay(
                target.path(),
                target.server.as_ref(),
                &target.query,
                |write| write.visible,
            );
            let before = std::mem::replace(&mut self.targets[index].view, after.clone());
            let events = changes_between(&self.targets[index].query, &before, &after);
            let listeners = self.targets[index].listeners.clone();
            for event in events {
                for listener in listeners.iter().filter(|known| known.kind == event.kind) {
                    self.emit(listener, event.clone());
                }
            }
        }
    }

    fn emit(&mut self, listener: &Rc<EngineListener>, event: EngineEvent) {
        let listener = Rc::clone(listener);
        self.run(move || {
            if listener.live.get() {
                (listener.event)(&event);
            }
        });
    }

    fn write(
        &mut self,
        action: PutAction,
        path: &[String],
        data: Json,
        changes: Vec<(Path, Node)>,
        done: Done,
    ) {
        self.last_id += 1;
        let id = self.last_id;
        let paths: Vec<Path> = changes.iter().map(|(at, _)| at.clone()).collect();
        for at in &paths {
            self.override_transactions(at);
        }
        for (at, node) in &changes {
            self.add_write(id, at, node, true);
        }
        self.put(Put {
            id,
            action,
            path: path.to_vec(),
            data,
            hash: None,
            sent: false,
            owner: PutOwner::Write {
                paths: paths.clone(),
                done,
            },
        });
        self.refresh(&paths);
    }

    fn add_write(&mut self, id: u64, path: &[String], raw: &Node, visible: bool) -> Node {
        let node = raw.resolve(&self.local(path, |_| false), self.server_time());
        self.writes.push(Write {
            id,
            path: path.to_vec(),
            node: node.clone(),
            visible,
        });
        node
    }

    fn put(&mut self, put: Put) {
        let id = put.id;
        self.puts.push(put);
        if self.connected {
            self.send_put(id);
        }
        self.connect();
    }

    fn put_done(&mut self, put: Put, status: &str) {
        match put.owner {
            PutOwner::Write { paths, done } => {
                self.writes.retain(|write| write.id != put.id);
                self.refresh(&paths);
                self.finish(done, status);
                self.pump_transactions();
            }
            PutOwner::Transaction => self.transaction_replied(put.id, status),
        }
    }

    fn transaction_mut(&mut self, id: u64) -> Option<&mut Transaction> {
        self.transactions.iter_mut().find(|known| known.id == id)
    }

    fn override_transactions(&mut self, path: &[String]) {
        let mut ended = Vec::new();
        for transaction in &mut self.transactions {
            if overlaps(path, &transaction.path) {
                transaction.overridden = true;
                if transaction.status == TransactionStatus::Ready {
                    ended.push(transaction.id);
                }
            }
        }
        for id in ended {
            self.end_transaction(id, Err(status_error("set")));
        }
    }

    fn compute(&mut self, id: u64) {
        self.drop_write(id);
        let input = self.transaction_input(id);
        let Some(transaction) = self.transaction_mut(id) else {
            return;
        };
        transaction.status = TransactionStatus::Computing;
        transaction.input = input.clone();
        let update = Rc::clone(&transaction.update);
        self.outputs.push(Output::Compute {
            id,
            update,
            input: input.to_json(false),
        });
    }

    fn transaction_input(&self, id: u64) -> Node {
        let later: Vec<&Transaction> = self
            .transactions
            .iter()
            .skip_while(|known| known.id != id)
            .collect();
        let Some(transaction) = later.first() else {
            return Node::empty();
        };
        self.local(&transaction.path, |write| {
            later.iter().any(|known| known.write_id == write.id)
        })
    }

    fn pump_transactions(&mut self) {
        let ready: Vec<u64> = self
            .transactions
            .iter()
            .enumerate()
            .filter(|(index, known)| {
                known.status == TransactionStatus::Ready
                    && !self.transactions[..*index]
                        .iter()
                        .any(|earlier| overlaps(&earlier.path, &known.path))
            })
            .map(|(_, known)| known.id)
            .collect();
        for id in ready {
            let input = self.transaction_input(id);
            let Some(transaction) = self.transaction_mut(id) else {
                continue;
            };
            if input == transaction.input {
                self.send_transaction(id);
            } else {
                self.compute(id);
            }
        }
    }

    fn send_transaction(&mut self, id: u64) {
        let Some(transaction) = self.transaction_mut(id) else {
            return;
        };
        transaction.status = TransactionStatus::Sent;
        let put = Put {
            id,
            action: PutAction::Set,
            path: transaction.path.clone(),
            data: transaction.data.clone(),
            hash: Some(transaction.input.hash().to_owned()),
            sent: false,
            owner: PutOwner::Transaction,
        };
        self.put(put);
    }

    fn transaction_replied(&mut self, id: u64, status: &str) {
        let Some(transaction) = self.transaction_mut(id) else {
            return;
        };
        if status == "ok" {
            let output = transaction.output.clone();
            return self.end_transaction(id, Ok((true, output)));
        }
        if status != "datastale" {
            return self.end_transaction(id, Err(status_error(status)));
        }
        if transaction.overridden {
            return self.end_transaction(id, Err(status_error("set")));
        }
        transaction.attempts += 1;
        if transaction.attempts >= MAX_TRANSACTION_ATTEMPTS {
            return self.end_transaction(id, Err(status_error("maxretry")));
        }
        self.compute(id);
    }

    fn drop_write(&mut self, id: u64) {
        if let Some(transaction) = self.transaction_mut(id) {
            let write_id = std::mem::take(&mut transaction.write_id);
            self.writes.retain(|write| write.id != write_id);
        }
    }

    fn end_transaction(&mut self, id: u64, result: Result<(bool, Node), FirebaseError>) {
        self.drop_write(id);
        let Some(index) = self.transactions.iter().position(|known| known.id == id) else {
            return;
        };
        let transaction = self.transactions.remove(index);
        self.refresh(std::slice::from_ref(&transaction.path));
        self.run(move || (transaction.done)(result));
        self.remove_listener(
            &transaction.path,
            &QueryParams::default(),
            &transaction.listener,
        );
        self.pump_transactions();
    }
}

fn source_of(target: &Target, whole: &[Path]) -> TargetKey {
    whole
        .iter()
        .filter(|path| target.path().starts_with(path))
        .min_by_key(|path| path.len())
        .map_or_else(|| target.own_listen(), |path| default_key(path))
}

fn listen_key(target: &Target, whole: &[Path]) -> Option<TargetKey> {
    let source = source_of(target, whole);
    (source == target.own_listen()).then_some(source)
}

fn value_event(node: &Node) -> EngineEvent {
    EngineEvent {
        kind: EventType::Value,
        key: None,
        node: node.clone(),
        previous: None,
    }
}

fn changes_between(query: &QueryParams, before: &View, after: &View) -> Vec<EngineEvent> {
    let mut events = Vec::new();
    let node = &after.node;
    if !node.is(&before.node) {
        let old = before.node.children();
        let removed: BTreeMap<String, Node> = old
            .iter()
            .filter(|(key, _)| !node.children().contains_key(*key))
            .map(|(key, child)| (key.clone(), child.clone()))
            .collect();
        for (key, child) in query.sorted(&Node::of_children(removed)) {
            events.push(EngineEvent {
                kind: EventType::ChildRemoved,
                key: Some(key),
                node: child,
                previous: None,
            });
        }
        let changed = |key: &str, child: &Node| match old.get(key) {
            None => vec![EventType::ChildAdded],
            Some(previous) if previous == child => Vec::new(),
            Some(previous) if query.moves(previous, child) => {
                vec![EventType::ChildMoved, EventType::ChildChanged]
            }
            Some(_) => vec![EventType::ChildChanged],
        };
        let kinds: HashMap<&String, Vec<EventType>> = node
            .children()
            .iter()
            .map(|(key, child)| (key, changed(key, child)))
            .filter(|(_, kinds)| !kinds.is_empty())
            .collect();
        let order = if kinds.is_empty() {
            Vec::new()
        } else {
            query.sorted(node)
        };
        for kind in [
            EventType::ChildAdded,
            EventType::ChildMoved,
            EventType::ChildChanged,
        ] {
            for (index, (key, child)) in order.iter().enumerate() {
                if kinds.get(key).is_some_and(|kinds| kinds.contains(&kind)) {
                    events.push(EngineEvent {
                        kind,
                        key: Some(key.clone()),
                        node: child.clone(),
                        previous: index.checked_sub(1).map(|index| order[index].0.clone()),
                    });
                }
            }
        }
    }
    let news = !before.complete || !events.is_empty() || !node.same_shell(&before.node);
    if after.complete && news {
        events.push(value_event(node));
    }
    events
}
