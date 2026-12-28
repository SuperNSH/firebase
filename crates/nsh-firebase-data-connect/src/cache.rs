use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
    rc::Rc,
    time::Duration,
};

use nsh_core::{prelude::try_os, storage::Storage, time::unix_ms};
use nsh_firebase_core::{LogLevel, logging::log, saved::cache_room};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};

use crate::wire::ServerResponse;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheStorage {
    Persistent,
    Memory,
}

impl Default for CacheStorage {
    fn default() -> Self {
        if cfg!(target_arch = "wasm32") {
            Self::Memory
        } else {
            Self::Persistent
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheSettings {
    pub storage: CacheStorage,
    pub max_age: Duration,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum QueryFetchPolicy {
    #[default]
    PreferCache,
    CacheOnly,
    ServerOnly,
}

const STORED_LIMIT: usize = 512 * 1024;

type Fields = Map<String, JsonValue>;

#[derive(Default, Serialize, Deserialize)]
struct Node {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    entity: Option<String>,
    #[serde(default)]
    fields: Vec<String>,
    #[serde(default)]
    scalars: Fields,
    #[serde(default)]
    objects: BTreeMap<String, Node>,
    #[serde(default)]
    lists: BTreeMap<String, Vec<Node>>,
}

impl Node {
    fn hydrate(&self, entities: &BTreeMap<String, Entity>) -> JsonValue {
        let values = self.entity.as_ref().and_then(|id| entities.get(id));
        let mut data = self.scalars.clone();
        for field in &self.fields {
            let value = values.and_then(|entity| entity.values.get(field));
            data.insert(field.clone(), value.cloned().unwrap_or_default());
        }
        for (key, node) in &self.objects {
            data.insert(key.clone(), node.hydrate(entities));
        }
        for (key, nodes) in &self.lists {
            let items = nodes.iter().map(|node| node.hydrate(entities));
            data.insert(key.clone(), items.collect());
        }
        data.into()
    }

    fn collect_entities<'a>(&'a self, into: &mut BTreeSet<&'a str>) {
        into.extend(self.entity.as_deref());
        for node in self.objects.values().chain(self.lists.values().flatten()) {
            node.collect_entities(into);
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tree {
    root: Node,
    ttl_ms: f64,
    cached_at: f64,
    accessed_at: f64,
}

#[derive(Default, Serialize, Deserialize)]
struct Entity {
    values: Fields,
    queries: BTreeSet<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Store {
    trees: BTreeMap<String, Tree>,
    entities: BTreeMap<String, Entity>,
}

fn written<T: Serialize>(value: &T) -> usize {
    serde_json::to_string(value).map_or(0, |text| text.len())
}

impl Store {
    fn evict_oldest(&mut self, excess: usize) -> bool {
        let mut oldest: Vec<(f64, usize, String)> = self
            .trees
            .iter()
            .map(|(query, tree)| (tree.accessed_at, written(tree), query.clone()))
            .collect();
        oldest.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut freed = 0;
        let mut gone = BTreeSet::new();
        for (_, length, query) in oldest {
            if freed >= excess {
                break;
            }
            freed += length + query.len();
            self.trees.remove(&query);
            gone.insert(query);
        }
        let mut used = BTreeSet::new();
        for tree in self.trees.values() {
            tree.root.collect_entities(&mut used);
        }
        self.entities.retain(|id, _| used.contains(id.as_str()));
        for entity in self.entities.values_mut() {
            entity.queries.retain(|query| !gone.contains(query));
        }
        !gone.is_empty()
    }
}

type Path = Vec<JsonValue>;

fn joined(path: &[JsonValue], more: impl IntoIterator<Item = JsonValue>) -> Path {
    path.iter().cloned().chain(more).collect()
}

fn entity_paths(extensions: &JsonValue) -> HashMap<Path, String> {
    let mut paths = HashMap::new();
    for item in extensions["dataConnect"].as_array().into_iter().flatten() {
        let Some(path) = item["path"].as_array() else {
            continue;
        };
        if let Some(id) = item["entityId"].as_str() {
            paths.insert(path.clone(), id.to_owned());
        }
        let ids = item["entityIds"].as_array().into_iter().flatten();
        for (index, id) in ids.enumerate() {
            if let Some(id) = id.as_str() {
                paths.insert(joined(path, [index.into()]), id.to_owned());
            }
        }
    }
    paths
}

struct Dehydration<'a> {
    query: &'a str,
    entities: &'a mut BTreeMap<String, Entity>,
    paths: HashMap<Path, String>,
    impacted: BTreeSet<String>,
}

impl Dehydration<'_> {
    fn node(&mut self, data: &Fields, path: &[JsonValue]) -> Node {
        let mut node = Node::default();
        for (key, value) in data {
            let name = || JsonValue::from(key.clone());
            match value {
                JsonValue::Object(fields) => {
                    let child = self.node(fields, &joined(path, [name()]));
                    node.objects.insert(key.clone(), child);
                }
                JsonValue::Array(items)
                    if !items.is_empty() && items.iter().all(JsonValue::is_object) =>
                {
                    let objects = items.iter().filter_map(JsonValue::as_object).enumerate();
                    let children = objects
                        .map(|(index, fields)| {
                            self.node(fields, &joined(path, [name(), index.into()]))
                        })
                        .collect();
                    node.lists.insert(key.clone(), children);
                }
                _ => {
                    node.scalars.insert(key.clone(), value.clone());
                }
            }
        }
        if let Some(id) = self.paths.get(path).cloned() {
            let scalars = std::mem::take(&mut node.scalars);
            node.fields = scalars.keys().cloned().collect();
            self.store(&id, scalars);
            node.entity = Some(id);
        }
        node
    }

    fn store(&mut self, id: &str, scalars: Fields) {
        let entity = self.entities.entry(id.to_owned()).or_default();
        let changed = scalars
            .iter()
            .any(|(key, value)| entity.values.get(key) != Some(value));
        if changed {
            let others = entity.queries.iter().filter(|query| *query != self.query);
            self.impacted.extend(others.cloned());
        }
        entity.values.extend(scalars);
        entity.queries.insert(self.query.to_owned());
    }
}

pub struct QueryCache {
    settings: CacheSettings,
    scope: String,
    stores: RefCell<HashMap<String, Rc<RefCell<Store>>>>,
}

impl QueryCache {
    pub fn new(settings: CacheSettings, scope: &str) -> Self {
        Self {
            settings,
            scope: scope.to_owned(),
            stores: RefCell::default(),
        }
    }

    pub fn read(&self, user: Option<&str>, query: &str, allow_stale: bool) -> Option<JsonValue> {
        let store = self.store(user);
        let Store { trees, entities } = &mut *store.borrow_mut();
        let tree = trees.get_mut(query)?;
        let now = unix_ms();
        if !allow_stale && now - tree.cached_at > tree.ttl_ms {
            return None;
        }
        tree.accessed_at = now;
        Some(tree.root.hydrate(entities))
    }

    pub fn write(
        &self,
        user: Option<&str>,
        query: &str,
        response: &ServerResponse,
    ) -> BTreeSet<String> {
        let Some(data) = response.data.as_object() else {
            return BTreeSet::new();
        };
        let store = self.store(user);
        let mut store = store.borrow_mut();
        let mut dehydration = Dehydration {
            query,
            entities: &mut store.entities,
            paths: entity_paths(&response.extensions),
            impacted: BTreeSet::new(),
        };
        let root = dehydration.node(data, &[]);
        let impacted = dehydration.impacted;
        let now = unix_ms();
        let ttl = response.extensions["ttl"].as_f64();
        let tree = Tree {
            root,
            ttl_ms: ttl.unwrap_or(self.settings.max_age.as_secs_f64()) * 1000.0,
            cached_at: now,
            accessed_at: now,
        };
        store.trees.insert(query.to_owned(), tree);
        if self.is_persistent() {
            self.save(user, &mut store);
        }
        impacted
    }

    fn is_persistent(&self) -> bool {
        self.settings.storage == CacheStorage::Persistent && try_os().is_some()
    }

    fn key(&self, user: Option<&str>) -> String {
        let scope = &self.scope;
        match user {
            Some(user) => format!("nsh.firebase.data-connect.{scope}.user.{user}"),
            None => format!("nsh.firebase.data-connect.{scope}.anonymous"),
        }
    }

    fn store(&self, user: Option<&str>) -> Rc<RefCell<Store>> {
        let key = self.key(user);
        if let Some(store) = self.stores.borrow().get(&key) {
            return Rc::clone(store);
        }
        let store = Rc::new(RefCell::new(self.load(&key)));
        self.stores.borrow_mut().insert(key, Rc::clone(&store));
        store
    }

    fn load(&self, key: &str) -> Store {
        if !self.is_persistent() {
            return Store::default();
        }
        let Some(text) = Storage::get_item(key) else {
            return Store::default();
        };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            log(
                LogLevel::Warn,
                "data-connect",
                "the stored cache could not be read; starting with an empty one",
            );
            Store::default()
        })
    }

    fn save(&self, user: Option<&str>, store: &mut Store) {
        let key = self.key(user);
        let own = format!("nsh.firebase.data-connect.{}.", self.scope);
        for known in Storage::get_all_keys() {
            let another = known
                .strip_prefix(&own)
                .is_some_and(|rest| rest == "anonymous" || rest.starts_with("user."));
            if another && known != key {
                Storage::remove_item(&known);
            }
        }
        let room = cache_room(&key, STORED_LIMIT);
        let mut text = serde_json::to_string(store).unwrap_or_default();
        while text.len() > room && store.evict_oldest(text.len() - room) {
            text = serde_json::to_string(store).unwrap_or_default();
        }
        if Storage::set_item(key, text).is_err() {
            log(
                LogLevel::Warn,
                "data-connect",
                "the cache could not be stored",
            );
        }
    }
}
