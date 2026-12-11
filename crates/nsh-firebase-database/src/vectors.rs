use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use nsh_firebase_core::FirebaseError;
use serde_json::Value as Json;

use crate::engine::{
    DisconnectAction, Done, EngineListener, EventType, Output, SyncEngine, Update,
};
use crate::node::{Node, compare_names, parse_path};
use crate::query::QueryParams;

const GET: &str = include_str!("../../../contract/engine-vectors/database/get.json");
const LISTEN: &str = include_str!("../../../contract/engine-vectors/database/listen.json");
const NODES: &str = include_str!("../../../contract/engine-vectors/database/nodes.json");
const PRESENCE: &str = include_str!("../../../contract/engine-vectors/database/presence.json");
const TRANSACTIONS: &str =
    include_str!("../../../contract/engine-vectors/database/transactions.json");
const WRITES: &str = include_str!("../../../contract/engine-vectors/database/writes.json");

type Events = Rc<RefCell<Vec<String>>>;

struct Harness {
    now: Rc<Cell<i64>>,
    engine: SyncEngine,
    listeners: HashMap<String, (Json, Rc<EngineListener>)>,
    sent: Vec<Json>,
    events: Events,
    outputs: Vec<String>,
}

fn parse(text: &str) -> Json {
    serde_json::from_str(text).unwrap()
}

fn text(json: &Json, name: &str) -> String {
    json[name].as_str().unwrap_or_default().to_owned()
}

fn limit(json: &Json) -> Option<u32> {
    json.as_u64().map(|count| count as u32)
}

fn query_of(json: &Json) -> QueryParams {
    let value = |name: &str| json.get(name).cloned();
    let string = |name: &str| json[name].as_str().map(str::to_owned);
    QueryParams {
        order_by: string("orderBy"),
        start_at: value("startAt"),
        start_after: value("startAfter"),
        start_key: string("startKey"),
        end_at: value("endAt"),
        end_before: value("endBefore"),
        end_key: string("endKey"),
        equal_to: value("equalTo"),
        limit_to_first: limit(&json["limitToFirst"]),
        limit_to_last: limit(&json["limitToLast"]),
    }
}

fn event_type(name: &str) -> EventType {
    match name {
        "value" => EventType::Value,
        "child_added" => EventType::ChildAdded,
        "child_changed" => EventType::ChildChanged,
        "child_moved" => EventType::ChildMoved,
        "child_removed" => EventType::ChildRemoved,
        other => panic!("unknown event {other}"),
    }
}

fn shown(node: &Node) -> String {
    node.to_json(true).to_string()
}

fn name_of(name: Option<&String>) -> &str {
    name.map_or("null", String::as_str)
}

fn strings(json: &Json) -> Vec<String> {
    serde_json::from_value(json.clone()).unwrap()
}

impl Harness {
    fn new() -> Self {
        let now = Rc::new(Cell::new(0));
        let clock = Rc::clone(&now);
        Self {
            now,
            engine: SyncEngine::new(move || clock.get()),
            listeners: HashMap::new(),
            sent: Vec::new(),
            events: Events::default(),
            outputs: Vec::new(),
        }
    }

    fn run(&mut self, name: &str, steps: &Json) {
        for (index, step) in steps.as_array().unwrap().iter().enumerate() {
            self.act(step);
            self.drain();
            let place = format!("{name}, step {index}");
            if let Some(expected) = step.get("sent") {
                let sent = Json::Array(std::mem::take(&mut self.sent));
                assert_eq!(sent, *expected, "{place}");
            }
            if let Some(expected) = step.get("events") {
                assert_eq!(self.events.take(), strings(expected), "{place}");
            }
            if let Some(expected) = step.get("outputs") {
                let outputs = std::mem::take(&mut self.outputs);
                assert_eq!(outputs, strings(expected), "{place}");
            }
        }
        assert_eq!(self.events.take(), Vec::<String>::new(), "{name}");
    }

    fn done(&self, operation: &Json) -> Done {
        let (id, events) = (text(operation, "id"), Rc::clone(&self.events));
        Box::new(move |result| {
            let code = result.map_or_else(|error| error.code, |()| "ok".to_owned());
            events.borrow_mut().push(format!("{id} {code}"));
        })
    }

    fn act(&mut self, step: &Json) {
        for (kind, operation) in step.as_object().unwrap() {
            let path = parse_path(operation["path"].as_str().unwrap_or_default());
            let (value, priority) = (&operation["value"], &operation["priority"]);
            match kind.as_str() {
                "at" => self.now.set(operation.as_i64().unwrap()),
                "auth" => self
                    .engine
                    .change_auth(operation.as_str().map(str::to_owned)),
                "lost" => self.engine.lost(),
                "cancelWrites" => self.engine.cancel_writes("write_cancelled"),
                "receive" => self.engine.receive(&operation.to_string()),
                "receiveText" => self.engine.receive(operation.as_str().unwrap()),
                "listen" => self.listen(operation),
                "unlisten" => self.unlisten(operation.as_str().unwrap()),
                "set" => {
                    let done = self.done(operation);
                    self.engine.set(&path, value, priority, done);
                }
                "update" => {
                    let done = self.done(operation);
                    self.engine.update(&path, value, done);
                }
                "onDisconnect" => {
                    let action = match operation["action"].as_str().unwrap() {
                        "o" => DisconnectAction::Set,
                        "om" => DisconnectAction::Merge,
                        _ => DisconnectAction::Cancel,
                    };
                    let done = self.done(operation);
                    self.engine
                        .on_disconnect(action, &path, value, priority, done);
                }
                "transaction" => self.transact(operation),
                "get" => self.get(operation),
                "sent" | "events" | "outputs" => {}
                other => panic!("unknown step {other}"),
            }
        }
    }

    fn listen(&mut self, operation: &Json) {
        let (id, kind) = (text(operation, "id"), text(operation, "type"));
        let (events, errors) = (Rc::clone(&self.events), Rc::clone(&self.events));
        let (name, refused) = (id.clone(), id.clone());
        let listener = EngineListener::new(
            event_type(&kind),
            move |event| {
                events.borrow_mut().push(format!(
                    "{name} {kind} {} {} {}",
                    name_of(event.key.as_ref()),
                    shown(&event.node),
                    name_of(event.previous.as_ref())
                ));
            },
            move |error| {
                errors
                    .borrow_mut()
                    .push(format!("{refused} {}", error.code));
            },
        );
        let path = parse_path(&text(operation, "path"));
        let query = query_of(&operation["query"]);
        self.engine.add_listener(&path, &query, &listener);
        self.listeners.insert(id, (operation.clone(), listener));
    }

    fn unlisten(&mut self, id: &str) {
        let (operation, listener) = &self.listeners[id];
        let path = parse_path(&text(operation, "path"));
        let query = query_of(&operation["query"]);
        self.engine.remove_listener(&path, &query, listener);
    }

    fn transact(&mut self, operation: &Json) {
        let add = operation["add"].as_i64();
        let update: Update = Rc::new(move |current| {
            Ok(add.map(|add| Json::from(current.as_i64().unwrap_or(0) + add)))
        });
        let (id, events) = (text(operation, "id"), Rc::clone(&self.events));
        let done = Box::new(move |result: Result<(bool, Node), FirebaseError>| {
            let line = match result {
                Ok((true, node)) => format!("{id} committed {}", shown(&node)),
                Ok((false, node)) => format!("{id} aborted {}", shown(&node)),
                Err(error) => format!("{id} {}", error.code),
            };
            events.borrow_mut().push(line);
        });
        let path = parse_path(&text(operation, "path"));
        let quiet = operation["quiet"] == true;
        self.engine.transaction(&path, update, !quiet, done);
    }

    fn get(&mut self, operation: &Json) {
        let (id, events) = (text(operation, "id"), Rc::clone(&self.events));
        let done = Box::new(move |result: Result<Node, FirebaseError>| {
            let line = match result {
                Ok(node) => format!("{id} ok {}", shown(&node)),
                Err(error) => format!("{id} {}", error.code),
            };
            events.borrow_mut().push(line);
        });
        let path = parse_path(&text(operation, "path"));
        self.engine.get(&path, &query_of(&operation["query"]), done);
    }

    fn drain(&mut self) {
        loop {
            let outputs = self.engine.take();
            if outputs.is_empty() {
                return;
            }
            for output in outputs {
                match output {
                    Output::Send(message) => self.sent.push(message["d"].clone()),
                    Output::Run(run) => run(),
                    Output::Compute { id, update, input } => {
                        self.engine.computed(id, update(&input));
                    }
                    Output::Connect => self.outputs.push("connect".to_owned()),
                    Output::AppCheck => self.outputs.push("appCheck".to_owned()),
                    Output::Warn(_) => self.outputs.push("warn".to_owned()),
                    Output::Host(host) => self.outputs.push(format!("host {host}")),
                    Output::Drop {
                        refresh_token,
                        stop,
                    } => {
                        let refresh = if refresh_token { " refresh" } else { "" };
                        let stop = if stop { " stop" } else { "" };
                        self.outputs.push(format!("drop{refresh}{stop}"));
                    }
                }
            }
        }
    }
}

fn run(cases: &str) {
    for case in parse(cases).as_array().unwrap() {
        Harness::new().run(case["name"].as_str().unwrap(), &case["steps"]);
    }
}

#[test]
fn gets_follow_the_vectors() {
    run(GET);
}

#[test]
fn listeners_follow_the_vectors() {
    run(LISTEN);
}

#[test]
fn presence_follows_the_vectors() {
    run(PRESENCE);
}

#[test]
fn transactions_follow_the_vectors() {
    run(TRANSACTIONS);
}

#[test]
fn writes_follow_the_vectors() {
    run(WRITES);
}

#[test]
fn values_hash_as_the_server_hashes_them() {
    for case in parse(NODES)["hashes"].as_array().unwrap() {
        assert_eq!(Node::from_json(&case[0]).hash(), case[1], "{}", case[0]);
    }
}

#[test]
fn values_read_back_as_the_app_wrote_them() {
    for case in parse(NODES)["values"].as_array().unwrap() {
        assert_eq!(Node::from_json(&case[0]).to_json(false), case[1]);
    }
}

#[test]
fn queries_name_and_order_values_as_the_server_does() {
    let nodes = parse(NODES);
    let children = Node::from_json(&nodes["queried"]);
    for case in nodes["queries"].as_array().unwrap() {
        let query = query_of(&case["query"]);
        assert_eq!(query.wire(), case["wire"]);
        let selected = query.sorted(&query.select(&children));
        let keys: Vec<String> = selected.into_iter().map(|(key, _)| key).collect();
        assert_eq!(keys, strings(&case["keys"]), "{}", case["query"]);
    }
}

#[test]
fn keys_are_in_number_order_then_in_letter_order() {
    let order = strings(&parse(NODES)["order"]);
    let mut keys = order.clone();
    keys.reverse();
    keys.sort_by(|a, b| compare_names(a, b));
    assert_eq!(keys, order);
}
