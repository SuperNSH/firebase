use nsh_firebase_core::FirebaseError;
use serde_json::Value as JsonValue;

use crate::{
    cache::{BundleRecord, LocalCache, NamedQueryRecord},
    firestore::Firestore,
    matcher::LiveDoc,
    order::compare_times,
    value::Timestamp,
    wire::{Object, invalid_argument, path_from_name},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Running,
    Success,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadBundleTaskProgress {
    pub documents_loaded: u64,
    pub total_documents: u64,
    pub bytes_loaded: u64,
    pub total_bytes: u64,
    pub task_state: TaskState,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BundleElement {
    pub(crate) json: Object,
    pub(crate) bytes: u64,
}

pub(crate) fn wire_time(value: &JsonValue) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    let seconds = match &value["seconds"] {
        JsonValue::String(text) => text.parse().ok()?,
        other => other.as_i64()?,
    };
    let nanos = match &value["nanos"] {
        JsonValue::Null => 0,
        JsonValue::String(text) => text.parse().ok()?,
        other => u32::try_from(other.as_u64()?).ok()?,
    };
    Timestamp::new(seconds, nanos).ok().map(Timestamp::to_wire)
}

pub(crate) fn read_bundle(bytes: &[u8]) -> Result<Vec<BundleElement>, FirebaseError> {
    let mut elements = Vec::new();
    let mut offset = 0;
    while offset < bytes.len() {
        while offset < bytes.len() && bytes[offset].is_ascii_whitespace() {
            offset += 1;
        }
        if offset == bytes.len() {
            break;
        }
        let mut end = offset;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == offset {
            return Err(invalid_argument(
                "a bundle element does not start with its length",
            ));
        }
        let length: usize = std::str::from_utf8(&bytes[offset..end])
            .ok()
            .and_then(|digits| digits.parse().ok())
            .ok_or_else(|| invalid_argument("a bundle element has a length that is too large"))?;
        let stop = end
            .checked_add(length)
            .filter(|stop| *stop <= bytes.len())
            .ok_or_else(|| invalid_argument("the bundle ends inside an element"))?;
        let json = match serde_json::from_slice::<JsonValue>(&bytes[end..stop]) {
            Ok(JsonValue::Object(json)) => json,
            Ok(_) => return Err(invalid_argument("a bundle element is not an object")),
            Err(_) => return Err(invalid_argument("a bundle element is not JSON")),
        };
        elements.push(BundleElement {
            json,
            bytes: (stop - offset) as u64,
        });
        offset = stop;
    }
    Ok(elements)
}

fn bundled_doc(document: &JsonValue, path: &str) -> LiveDoc {
    LiveDoc {
        path: path.to_owned(),
        fields: document["fields"].as_object().cloned().unwrap_or_default(),
        create_time: wire_time(&document["createTime"]),
        update_time: wire_time(&document["updateTime"]),
    }
}

fn named_query_of(named: &JsonValue) -> Result<NamedQueryRecord, FirebaseError> {
    let bundled = &named["bundledQuery"];
    match (
        named["name"].as_str(),
        bundled["parent"].as_str(),
        bundled
            .get("structuredQuery")
            .filter(|query| query.is_object()),
    ) {
        (Some(name), Some(parent), Some(query)) => Ok(NamedQueryRecord {
            name: name.to_owned(),
            parent: parent.to_owned(),
            query: query.clone(),
            limit_to_last: bundled["limitType"] == "LAST",
            read_time: wire_time(&named["readTime"]),
        }),
        _ => Err(invalid_argument(
            "a named query in the bundle has no name, parent or query",
        )),
    }
}

fn path_of(name: &JsonValue) -> Result<String, FirebaseError> {
    Ok(path_from_name(name.as_str())?.join("/"))
}

fn count(value: &JsonValue, fallback: u64) -> u64 {
    match value {
        JsonValue::String(text) => text.parse().unwrap_or(fallback),
        other => other.as_u64().unwrap_or(fallback),
    }
}

pub(crate) fn apply_bundle(
    cache: &mut LocalCache,
    bytes: &[u8],
    report: &mut dyn FnMut(LoadBundleTaskProgress),
) -> Result<LoadBundleTaskProgress, FirebaseError> {
    let elements = read_bundle(bytes)?;
    let Some((first, rest)) = elements.split_first() else {
        return Err(invalid_argument("a bundle starts with its metadata"));
    };
    let metadata = first.json.get("metadata").unwrap_or(&JsonValue::Null);
    let Some(id) = metadata["id"].as_str() else {
        return Err(invalid_argument("a bundle starts with its metadata"));
    };
    let total_documents = count(&metadata["totalDocuments"], 0);
    let total_bytes = count(&metadata["totalBytes"], bytes.len() as u64);
    let create_time = wire_time(&metadata["createTime"]);
    let success = LoadBundleTaskProgress {
        documents_loaded: total_documents,
        total_documents,
        bytes_loaded: total_bytes,
        total_bytes,
        task_state: TaskState::Success,
    };
    let known = cache
        .bundle(id)
        .and_then(|bundle| bundle.create_time.as_deref());
    if let (Some(known), Some(create_time)) = (known, create_time.as_deref())
        && compare_times(known, create_time).is_ge()
    {
        report(success);
        return Ok(success);
    }
    let mut progress = LoadBundleTaskProgress {
        documents_loaded: 0,
        bytes_loaded: 0,
        task_state: TaskState::Running,
        ..success
    };
    report(progress);
    let mut documents = Vec::new();
    let mut queries = Vec::new();
    let mut expecting: Option<String> = None;
    for element in rest {
        let json = &element.json;
        progress.bytes_loaded += element.bytes;
        let mut loaded = false;
        if json.get("metadata").is_some_and(JsonValue::is_object) {
            return Err(invalid_argument("the bundle has its metadata twice"));
        }
        let document = json.get("document").filter(|document| document.is_object());
        if expecting.is_some() && document.is_none() {
            return Err(invalid_argument(
                "a bundled document is missing after its metadata",
            ));
        }
        if let Some(named) = json.get("namedQuery").filter(|named| named.is_object()) {
            queries.push(named_query_of(named)?);
        }
        if let Some(meta) = json.get("documentMetadata").filter(|meta| meta.is_object()) {
            let path = path_of(&meta["name"])?;
            if meta["exists"] == true {
                expecting = Some(path);
            } else {
                documents.push((path, None));
                loaded = true;
            }
        }
        if let Some(document) = document {
            let path = path_of(&document["name"])?;
            if expecting.as_deref() != Some(path.as_str()) {
                return Err(invalid_argument(
                    "a bundled document comes without its metadata",
                ));
            }
            expecting = None;
            let doc = bundled_doc(document, &path);
            documents.push((path, Some(doc)));
            loaded = true;
        }
        if loaded {
            progress.documents_loaded += 1;
            report(progress);
        }
    }
    if expecting.is_some() {
        return Err(invalid_argument(
            "the bundle ends before a document its metadata announced",
        ));
    }
    if progress.documents_loaded != total_documents {
        return Err(invalid_argument(format!(
            "the bundle announced {total_documents} documents and holds {}",
            progress.documents_loaded
        )));
    }
    for (path, doc) in documents {
        cache.remember(&path, doc);
    }
    for query in queries {
        cache.save_named_query(query);
    }
    cache.save_bundle(BundleRecord {
        id: id.to_owned(),
        create_time,
    });
    report(success);
    Ok(success)
}

type ProgressObserver = Box<dyn FnMut(&LoadBundleTaskProgress)>;

pub struct LoadBundleTask {
    firestore: Firestore,
    bytes: Vec<u8>,
    observers: Vec<ProgressObserver>,
}

impl LoadBundleTask {
    pub(crate) fn new(firestore: Firestore, bytes: Vec<u8>) -> Self {
        Self {
            firestore,
            bytes,
            observers: Vec::new(),
        }
    }

    pub fn on_progress(mut self, observer: impl FnMut(&LoadBundleTaskProgress) + 'static) -> Self {
        self.observers.push(Box::new(observer));
        self
    }

    pub async fn wait(mut self) -> Result<LoadBundleTaskProgress, FirebaseError> {
        self.firestore.assert_running()?;
        let mut reported = Vec::new();
        let bytes = std::mem::take(&mut self.bytes);
        let result = self.firestore.with_cache(|cache| {
            apply_bundle(cache, &bytes, &mut |progress| reported.push(progress))
        });
        if result.is_err() {
            let last = reported.last().copied().unwrap_or(LoadBundleTaskProgress {
                documents_loaded: 0,
                total_documents: 0,
                bytes_loaded: 0,
                total_bytes: 0,
                task_state: TaskState::Running,
            });
            reported.push(LoadBundleTaskProgress {
                task_state: TaskState::Error,
                ..last
            });
        }
        if result.is_ok() {
            self.firestore.schedule_save();
        }
        for progress in &reported {
            for observer in &mut self.observers {
                observer(progress);
            }
        }
        result
    }
}
