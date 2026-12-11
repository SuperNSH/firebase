use std::collections::BTreeMap;

use serde_json::{Value as JsonValue, json};

use crate::{
    engine::{ViewDoc, arrange},
    matcher::{LiveDoc, LiveTarget, matches},
    mutation::{apply_write, write_path},
    order::compare_times,
    wire::path_from_name,
};

pub(crate) const MAX_CACHED_DOCUMENTS: usize = 10_000;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NamedQueryRecord {
    pub(crate) name: String,
    pub(crate) parent: String,
    pub(crate) query: JsonValue,
    pub(crate) limit_to_last: bool,
    pub(crate) read_time: Option<String>,
}

impl NamedQueryRecord {
    pub(crate) fn to_json(&self) -> JsonValue {
        json!({
            "name": self.name,
            "parent": self.parent,
            "query": self.query,
            "limitToLast": self.limit_to_last,
            "readTime": self.read_time,
        })
    }

    pub(crate) fn from_json(json: &JsonValue) -> Option<Self> {
        Some(Self {
            name: json["name"].as_str()?.to_owned(),
            parent: json["parent"].as_str()?.to_owned(),
            query: json.get("query").filter(|query| query.is_object())?.clone(),
            limit_to_last: json["limitToLast"] == true,
            read_time: json["readTime"].as_str().map(str::to_owned),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BundleRecord {
    pub(crate) id: String,
    pub(crate) create_time: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Overlaid {
    pub(crate) doc: Option<LiveDoc>,
    pub(crate) pending: bool,
}

pub(crate) type Overlay<'a> = &'a dyn Fn(&str, Option<LiveDoc>) -> Overlaid;

pub(crate) fn unchanged(_: &str, doc: Option<LiveDoc>) -> Overlaid {
    Overlaid {
        doc,
        pending: false,
    }
}

pub(crate) fn wire_doc(document: &JsonValue) -> Option<LiveDoc> {
    let path = path_from_name(document["name"].as_str()).ok()?.join("/");
    Some(LiveDoc {
        path,
        fields: document["fields"].as_object().cloned().unwrap_or_default(),
        create_time: document["createTime"].as_str().map(str::to_owned),
        update_time: document["updateTime"].as_str().map(str::to_owned),
    })
}

fn saved_doc(path: &str, doc: Option<&LiveDoc>) -> JsonValue {
    match doc {
        None => json!({ "path": path, "missing": true }),
        Some(doc) => json!({
            "path": path,
            "fields": doc.fields,
            "createTime": doc.create_time,
            "updateTime": doc.update_time,
        }),
    }
}

fn doc_of(saved: &JsonValue) -> Option<(String, Option<LiveDoc>)> {
    let path = saved["path"].as_str()?.to_owned();
    if saved["missing"] == true {
        return Some((path, None));
    }
    let doc = LiveDoc {
        path: path.clone(),
        fields: saved["fields"].as_object().cloned().unwrap_or_default(),
        create_time: saved["createTime"].as_str().map(str::to_owned),
        update_time: saved["updateTime"].as_str().map(str::to_owned),
    };
    Some((path, Some(doc)))
}

fn list(value: &JsonValue) -> &[JsonValue] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub(crate) struct LocalCache {
    database_name: String,
    max_documents: usize,
    documents: BTreeMap<String, (u64, Option<LiveDoc>)>,
    next: u64,
    named_queries: BTreeMap<String, NamedQueryRecord>,
    bundles: BTreeMap<String, BundleRecord>,
    pending: BTreeMap<u64, Vec<JsonValue>>,
    saved: Vec<Vec<JsonValue>>,
}

impl LocalCache {
    pub(crate) fn new(database_name: &str) -> Self {
        Self::with_limit(database_name, MAX_CACHED_DOCUMENTS)
    }

    pub(crate) fn with_limit(database_name: &str, max_documents: usize) -> Self {
        Self {
            database_name: database_name.to_owned(),
            max_documents,
            documents: BTreeMap::new(),
            next: 0,
            named_queries: BTreeMap::new(),
            bundles: BTreeMap::new(),
            pending: BTreeMap::new(),
            saved: Vec::new(),
        }
    }

    fn put(&mut self, path: &str, doc: Option<LiveDoc>) {
        self.next += 1;
        self.documents.insert(path.to_owned(), (self.next, doc));
    }

    pub(crate) fn remember(&mut self, path: &str, doc: Option<LiveDoc>) {
        let known = self.documents.get(path).and_then(|(_, doc)| doc.as_ref());
        let known_time = known.and_then(|doc| doc.update_time.as_deref());
        let time = doc.as_ref().and_then(|doc| doc.update_time.as_deref());
        if let (Some(known_time), Some(time)) = (known_time, time)
            && compare_times(known_time, time).is_gt()
        {
            return;
        }
        let doc = doc.map(|doc| LiveDoc {
            path: path.to_owned(),
            ..doc
        });
        self.put(path, doc);
        while self.documents.len() > self.max_documents {
            let oldest = self
                .documents
                .iter()
                .min_by_key(|(_, (order, _))| *order)
                .map(|(path, _)| path.clone());
            match oldest {
                Some(oldest) => self.documents.remove(&oldest),
                None => break,
            };
        }
    }

    pub(crate) fn lookup(&self, path: &str) -> Option<Option<&LiveDoc>> {
        self.documents.get(path).map(|(_, doc)| doc.as_ref())
    }

    pub(crate) fn read(&self, path: &str, overlay: Overlay) -> Option<Overlaid> {
        let known = self.lookup(path);
        let overlaid = overlay(path, known.flatten().cloned());
        if known.is_none() && !overlaid.pending {
            return None;
        }
        Some(overlaid)
    }

    pub(crate) fn query(
        &self,
        target: &LiveTarget,
        overlay: Overlay,
        written: &[String],
    ) -> Vec<ViewDoc> {
        let mut paths: Vec<&str> = self.documents.keys().map(String::as_str).collect();
        paths.extend(written.iter().map(String::as_str));
        paths.sort_unstable();
        paths.dedup();
        let mut docs = Vec::new();
        for path in paths {
            let known = self.lookup(path).flatten().cloned();
            let Overlaid { doc, pending } = overlay(path, known);
            if let Some(doc) = doc
                && matches(target, &doc, &self.database_name)
            {
                docs.push(ViewDoc { doc, pending });
            }
        }
        arrange(target, docs, &self.database_name)
    }

    pub(crate) fn acknowledge(&mut self, writes: &[JsonValue], commit_time: Option<&str>) {
        for write in writes {
            let path = write_path(write);
            let transforms = write["updateTransforms"]
                .as_array()
                .is_some_and(|transforms| !transforms.is_empty());
            if transforms {
                self.documents.remove(&path);
                continue;
            }
            let whole = write["delete"].is_string() || !write["updateMask"].is_object();
            let known = self.lookup(&path).map(|doc| doc.cloned());
            if known.is_none() && !whole {
                continue;
            }
            let mut doc = apply_write(known.flatten(), write, &path);
            if let (Some(doc), Some(time)) = (doc.as_mut(), commit_time) {
                doc.update_time = Some(time.to_owned());
            }
            self.put(&path, doc);
        }
    }

    pub(crate) fn add_pending(&mut self, id: u64, writes: Vec<JsonValue>) {
        self.pending.insert(id, writes);
    }

    pub(crate) fn remove_pending(&mut self, id: u64) {
        self.pending.remove(&id);
    }

    pub(crate) fn pending_writes(&self) -> Vec<Vec<JsonValue>> {
        self.pending.values().cloned().collect()
    }

    pub(crate) fn take_saved_writes(&mut self) -> Vec<Vec<JsonValue>> {
        std::mem::take(&mut self.saved)
    }

    pub(crate) fn save_named_query(&mut self, record: NamedQueryRecord) {
        self.named_queries.insert(record.name.clone(), record);
    }

    pub(crate) fn named_query(&self, name: &str) -> Option<&NamedQueryRecord> {
        self.named_queries.get(name)
    }

    pub(crate) fn bundle(&self, id: &str) -> Option<&BundleRecord> {
        self.bundles.get(id)
    }

    pub(crate) fn save_bundle(&mut self, record: BundleRecord) {
        self.bundles.insert(record.id.clone(), record);
    }

    pub(crate) fn clear(&mut self) {
        self.documents.clear();
        self.named_queries.clear();
        self.bundles.clear();
        self.pending.clear();
        self.saved.clear();
    }

    fn saved_documents(&self) -> Vec<JsonValue> {
        let mut ordered: Vec<(&u64, &String, &Option<LiveDoc>)> = self
            .documents
            .iter()
            .map(|(path, (order, doc))| (order, path, doc))
            .collect();
        ordered.sort_by_key(|(order, _, _)| **order);
        ordered
            .into_iter()
            .map(|(_, path, doc)| saved_doc(path, doc.as_ref()))
            .collect()
    }

    fn state(&self, documents: &[JsonValue]) -> JsonValue {
        let named: Vec<JsonValue> = self
            .named_queries
            .values()
            .map(NamedQueryRecord::to_json)
            .collect();
        let bundles: Vec<JsonValue> = self
            .bundles
            .values()
            .map(|bundle| json!({ "id": bundle.id, "createTime": bundle.create_time }))
            .collect();
        let mut writes = self.saved.clone();
        writes.extend(self.pending_writes());
        json!({
            "documents": documents,
            "namedQueries": named,
            "bundles": bundles,
            "writes": writes,
        })
    }

    pub(crate) fn trimmed(&self, max_bytes: usize) -> String {
        let mut documents = self.saved_documents();
        let mut text = self.state(&documents).to_string();
        while text.len() > max_bytes && !documents.is_empty() {
            documents.remove(0);
            text = self.state(&documents).to_string();
        }
        text
    }

    pub(crate) fn restore(&mut self, saved: &JsonValue) {
        self.clear();
        for entry in list(&saved["documents"]) {
            if let Some((path, doc)) = doc_of(entry) {
                self.put(&path, doc);
            }
        }
        for entry in list(&saved["namedQueries"]) {
            if let Some(record) = NamedQueryRecord::from_json(entry) {
                self.save_named_query(record);
            }
        }
        for entry in list(&saved["bundles"]) {
            if let Some(id) = entry["id"].as_str() {
                self.save_bundle(BundleRecord {
                    id: id.to_owned(),
                    create_time: entry["createTime"].as_str().map(str::to_owned),
                });
            }
        }
        self.saved = list(&saved["writes"])
            .iter()
            .filter_map(|writes| {
                let writes = writes.as_array()?;
                writes
                    .iter()
                    .all(JsonValue::is_object)
                    .then(|| writes.clone())
            })
            .collect();
    }
}
