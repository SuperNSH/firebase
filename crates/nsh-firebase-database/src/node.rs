use std::cell::OnceCell;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::rc::Rc;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Map, Value as Json, json};
use sha1::{Digest, Sha1};

pub(crate) type Path = Vec<String>;

pub(crate) const MIN_NAME: &str = "[MIN_NAME]";
pub(crate) const MAX_NAME: &str = "[MAX_NAME]";
pub(crate) const PRIORITY: &str = ".priority";
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

pub(crate) fn parse_path(path: &str) -> Path {
    path.split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(crate) fn join_path(path: &[String]) -> String {
    format!("/{}", path.join("/"))
}

pub(crate) fn overlaps(a: &[String], b: &[String]) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

fn int32(key: &str) -> Option<i32> {
    let value: i32 = key.parse().ok()?;
    (value.to_string() == key).then_some(value)
}

pub(crate) fn compare_names(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    if a == MIN_NAME || b == MAX_NAME {
        return Ordering::Less;
    }
    if a == MAX_NAME || b == MIN_NAME {
        return Ordering::Greater;
    }
    match (int32(a), int32(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => compare_text(a, b),
    }
}

fn compare_text(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

pub(crate) fn number(value: f64) -> Json {
    if value.fract() == 0.0 && value.abs() <= MAX_SAFE_INTEGER {
        return Json::from(value as i64);
    }
    Json::from(value)
}

fn plain(leaf: &Json) -> Json {
    match leaf {
        Json::Number(n) if n.is_f64() => number(n.as_f64().unwrap_or_default()),
        other => other.clone(),
    }
}

fn hash_text(leaf: &Json) -> String {
    match leaf {
        Json::Number(n) => format!("number:{:016x}", n.as_f64().unwrap_or_default().to_bits()),
        Json::Bool(value) => format!("boolean:{value}"),
        Json::String(text) => format!("string:{text}"),
        other => format!("object:{other}"),
    }
}

fn sha1(text: &str) -> String {
    STANDARD.encode(Sha1::digest(text.as_bytes()))
}

#[derive(Clone)]
pub(crate) struct Node(Rc<Inner>);

struct Inner {
    leaf: Json,
    priority: Json,
    children: BTreeMap<String, Node>,
    hash: OnceCell<String>,
}

impl Node {
    fn new(leaf: Json, priority: Json, children: BTreeMap<String, Node>) -> Self {
        Self(Rc::new(Inner {
            leaf,
            priority,
            children,
            hash: OnceCell::new(),
        }))
    }

    pub(crate) fn empty() -> Self {
        Self::new(Json::Null, Json::Null, BTreeMap::new())
    }

    fn of_leaf(leaf: Json) -> Self {
        Self::new(leaf, Json::Null, BTreeMap::new())
    }

    pub(crate) fn of_children(children: BTreeMap<String, Node>) -> Self {
        Self::new(Json::Null, Json::Null, children)
    }

    pub(crate) fn from_json(json: &Json) -> Self {
        Self::from_json_with(json, &Json::Null)
    }

    pub(crate) fn from_json_with(json: &Json, priority: &Json) -> Self {
        match json {
            Json::Null => Self::empty(),
            Json::Array(items) => {
                let children = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| (index.to_string(), item));
                Self::branch(children, priority)
            }
            Json::Object(entries) => {
                let own = match entries.get(PRIORITY) {
                    None | Some(Json::Null) => priority,
                    Some(own) => own,
                };
                if let Some(value) = entries.get(".value") {
                    return Self::from_json_with(value, own);
                }
                if let Some(operation) = entries.get(".sv") {
                    return Self::new(json!({ ".sv": operation }), own.clone(), BTreeMap::new());
                }
                let children = entries.iter().map(|(key, value)| (key.clone(), value));
                Self::branch(children, own)
            }
            leaf => Self::new(plain(leaf), plain(priority), BTreeMap::new()),
        }
    }

    fn branch<'a>(entries: impl Iterator<Item = (String, &'a Json)>, priority: &Json) -> Self {
        let children: BTreeMap<String, Node> = entries
            .filter(|(key, _)| !key.starts_with('.'))
            .map(|(key, value)| (key, Self::from_json(value)))
            .filter(|(_, node)| !node.is_empty())
            .collect();
        if children.is_empty() {
            return Self::empty();
        }
        Self::new(Json::Null, plain(priority), children)
    }

    pub(crate) fn leaf(&self) -> &Json {
        &self.0.leaf
    }

    pub(crate) fn priority(&self) -> &Json {
        &self.0.priority
    }

    pub(crate) fn children(&self) -> &BTreeMap<String, Node> {
        &self.0.children
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.leaf.is_null() && self.0.children.is_empty()
    }

    pub(crate) fn is(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    pub(crate) fn child(&self, key: &str) -> Self {
        if key == PRIORITY {
            return Self::of_leaf(self.0.priority.clone());
        }
        self.0
            .children
            .get(key)
            .cloned()
            .unwrap_or_else(Self::empty)
    }

    pub(crate) fn at(&self, path: &[String]) -> Self {
        path.iter().fold(self.clone(), |node, key| node.child(key))
    }

    pub(crate) fn with(&self, path: &[String], node: Self) -> Self {
        let Some((key, rest)) = path.split_first() else {
            return node;
        };
        self.with_child(key, self.child(key).with(rest, node))
    }

    fn with_child(&self, key: &str, node: Self) -> Self {
        if key == PRIORITY {
            return self.with_priority(node.leaf());
        }
        let known = self.0.children.get(key);
        let same = match known {
            Some(known) => known.is(&node),
            None => node.is_empty(),
        };
        if same {
            return self.clone();
        }
        let mut children = self.0.children.clone();
        if node.is_empty() {
            children.remove(key);
        } else {
            children.insert(key.to_owned(), node);
        }
        if children.is_empty() {
            return Self::empty();
        }
        Self::new(Json::Null, self.0.priority.clone(), children)
    }

    fn with_priority(&self, priority: &Json) -> Self {
        if self.is_empty() || *priority == self.0.priority {
            return self.clone();
        }
        Self::new(
            self.0.leaf.clone(),
            plain(priority),
            self.0.children.clone(),
        )
    }

    pub(crate) fn same_shell(&self, other: &Self) -> bool {
        self.0.leaf == other.0.leaf && self.0.priority == other.0.priority
    }

    pub(crate) fn to_json(&self, exported: bool) -> Json {
        if self.is_empty() {
            return Json::Null;
        }
        let priority = (exported && !self.0.priority.is_null()).then_some(&self.0.priority);
        if !self.0.leaf.is_null() {
            return match priority {
                Some(priority) => json!({ ".value": self.0.leaf, PRIORITY: priority }),
                None => self.0.leaf.clone(),
            };
        }
        let mut keys: Vec<&String> = self.0.children.keys().collect();
        keys.sort_by(|a, b| compare_names(a, b));
        if !exported && let Some(length) = array_length(&keys) {
            return (0..length)
                .map(|index| self.child(&index.to_string()).to_json(false))
                .collect();
        }
        let mut entries: Map<String, Json> = keys
            .into_iter()
            .map(|key| (key.clone(), self.0.children[key].to_json(exported)))
            .collect();
        if let Some(priority) = priority {
            entries.insert(PRIORITY.to_owned(), priority.clone());
        }
        Json::Object(entries)
    }

    pub(crate) fn hash(&self) -> &str {
        self.0.hash.get_or_init(|| self.compute_hash())
    }

    fn compute_hash(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut text = match &self.0.priority {
            Json::Null => String::new(),
            priority => format!("priority:{}:", hash_text(priority)),
        };
        if !self.0.leaf.is_null() {
            return sha1(&(text + &hash_text(&self.0.leaf)));
        }
        let mut entries: Vec<(&String, &Node)> = self.0.children.iter().collect();
        entries.sort_by(|a, b| {
            compare_nodes(&a.1.child(PRIORITY), &b.1.child(PRIORITY))
                .then_with(|| compare_names(a.0, b.0))
        });
        for (key, child) in entries {
            text.push_str(&format!(":{key}:{}", child.hash()));
        }
        sha1(&text)
    }

    pub(crate) fn resolve(&self, existing: &Self, now: i64) -> Self {
        let priority = resolve_leaf(&self.0.priority, &existing.child(PRIORITY), now);
        if !self.0.leaf.is_null() {
            let leaf = resolve_leaf(&self.0.leaf, existing, now);
            return Self::new(leaf, priority, BTreeMap::new());
        }
        let children = self
            .0
            .children
            .iter()
            .map(|(key, child)| (key.clone(), child.resolve(&existing.child(key), now)))
            .collect();
        Self::new(Json::Null, priority, children)
    }
}

impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.is(other) || (self.same_shell(other) && self.0.children == other.0.children)
    }
}

impl std::fmt::Debug for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Node({} children)", self.0.children.len())
    }
}

fn array_length(keys: &[&String]) -> Option<u64> {
    let index = |key: &String| {
        key.parse::<u64>()
            .ok()
            .filter(|index| index.to_string() == *key)
    };
    let last = keys
        .iter()
        .map(|key| index(key))
        .try_fold(0, |last, at| Some(at?.max(last)))?;
    (last < 2 * keys.len() as u64).then_some(last + 1)
}

fn resolve_leaf(leaf: &Json, existing: &Node, now: i64) -> Json {
    let Json::Object(deferred) = leaf else {
        return leaf.clone();
    };
    let operation = &deferred.get(".sv").cloned().unwrap_or_default();
    if operation == "timestamp" {
        return Json::from(now);
    }
    let Some(delta) = operation.get("increment").and_then(Json::as_f64) else {
        return Json::Null;
    };
    match existing.leaf().as_f64() {
        Some(value) => number(value + delta),
        None => number(delta),
    }
}

fn rank(node: &Node) -> u8 {
    match node.leaf() {
        Json::Null if node.is_empty() => 0,
        Json::Null => 5,
        Json::Bool(_) => 2,
        Json::Number(_) => 3,
        Json::String(_) => 4,
        Json::Array(_) | Json::Object(_) => 1,
    }
}

pub(crate) fn compare_nodes(a: &Node, b: &Node) -> Ordering {
    rank(a)
        .cmp(&rank(b))
        .then_with(|| match (a.leaf(), b.leaf()) {
            (Json::Bool(a), Json::Bool(b)) => a.cmp(b),
            (Json::Number(a), Json::Number(b)) => a
                .as_f64()
                .partial_cmp(&b.as_f64())
                .unwrap_or(Ordering::Equal),
            (Json::String(a), Json::String(b)) => compare_text(a, b),
            _ => Ordering::Equal,
        })
}
