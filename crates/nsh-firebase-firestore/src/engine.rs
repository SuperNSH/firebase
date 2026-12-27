use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value as JsonValue;

use crate::{
    cache::Overlaid,
    matcher::{DocComparator, LiveDoc, LiveTarget, comparator, limit_of, matches},
    mutation::{apply_write, write_path},
    order::compare_times,
    snapshot::DocumentChangeType,
    wire::path_from_name,
};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ViewDoc {
    pub(crate) doc: LiveDoc,
    pub(crate) pending: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LiveChange {
    pub(crate) change_type: DocumentChangeType,
    pub(crate) doc: ViewDoc,
    pub(crate) old_index: Option<usize>,
    pub(crate) new_index: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Raised {
    pub(crate) id: i64,
    pub(crate) docs: Vec<ViewDoc>,
    pub(crate) changes: Vec<LiveChange>,
    pub(crate) from_cache: bool,
    pub(crate) has_pending_writes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LiveError {
    pub(crate) id: i64,
    pub(crate) code: String,
    pub(crate) message: String,
}

#[derive(Debug, Default)]
pub(crate) struct Outcome {
    pub(crate) raised: Vec<Raised>,
    pub(crate) errors: Vec<LiveError>,
    pub(crate) relisten: Vec<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EngineSizes {
    pub(crate) targets: usize,
    pub(crate) documents: usize,
    pub(crate) batches: usize,
}

struct TargetState {
    target: LiveTarget,
    include_metadata_changes: bool,
    current: bool,
    resume_token: Option<String>,
    members: BTreeSet<String>,
    incoming: Option<BTreeSet<String>>,
    view: Option<Vec<ViewDoc>>,
    from_cache: bool,
    has_pending_writes: bool,
    seeded: BTreeMap<String, LiveDoc>,
}

struct RemoteEntry {
    doc: Option<LiveDoc>,
    local: bool,
    commit_time: Option<String>,
}

struct Batch {
    id: u64,
    writes: Vec<(String, JsonValue)>,
}

const GRPC_CODES: [&str; 17] = [
    "ok",
    "cancelled",
    "unknown",
    "invalid-argument",
    "deadline-exceeded",
    "not-found",
    "already-exists",
    "permission-denied",
    "resource-exhausted",
    "failed-precondition",
    "aborted",
    "out-of-range",
    "unimplemented",
    "internal",
    "unavailable",
    "data-loss",
    "unauthenticated",
];

pub(crate) fn code_for_status(status: &JsonValue) -> String {
    let index = status
        .as_u64()
        .or_else(|| status.as_str().and_then(|text| text.parse().ok()));
    let name = index
        .and_then(|index| GRPC_CODES.get(usize::try_from(index).ok()?).copied())
        .filter(|name| *name != "ok")
        .unwrap_or("unknown");
    format!("firestore/{name}")
}

fn live_doc(document: &JsonValue) -> Option<LiveDoc> {
    let path = path_from_name(document["name"].as_str()).ok()?.join("/");
    Some(LiveDoc {
        path,
        fields: document["fields"].as_object().cloned().unwrap_or_default(),
        create_time: document["createTime"].as_str().map(str::to_owned),
        update_time: document["updateTime"].as_str().map(str::to_owned),
    })
}

fn ids(value: &JsonValue) -> Vec<i64> {
    let parse = |item: &JsonValue| item.as_i64().or_else(|| item.as_str()?.parse().ok());
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse)
        .collect()
}

fn position(list: &[ViewDoc], path: &str) -> Option<usize> {
    list.iter().position(|doc| doc.doc.path == path)
}

fn insert_sorted(list: &mut Vec<ViewDoc>, doc: ViewDoc, compare: &DocComparator) -> usize {
    let index = list
        .iter()
        .position(|known| compare(&known.doc, &doc.doc).is_ge())
        .unwrap_or(list.len());
    list.insert(index, doc);
    index
}

fn change(
    change_type: DocumentChangeType,
    doc: &ViewDoc,
    old_index: Option<usize>,
    new_index: Option<usize>,
) -> LiveChange {
    LiveChange {
        change_type,
        doc: doc.clone(),
        old_index,
        new_index,
    }
}

fn diff(
    previous: &[ViewDoc],
    next: &[ViewDoc],
    compare: &DocComparator,
    include_metadata_changes: bool,
) -> Vec<LiveChange> {
    let before: BTreeMap<&str, &ViewDoc> = previous
        .iter()
        .map(|doc| (doc.doc.path.as_str(), doc))
        .collect();
    let after: BTreeSet<&str> = next.iter().map(|doc| doc.doc.path.as_str()).collect();
    let mut tracker = previous.to_vec();
    let mut changes = Vec::new();
    for doc in previous
        .iter()
        .filter(|doc| !after.contains(doc.doc.path.as_str()))
    {
        let old_index = position(&tracker, &doc.doc.path);
        if let Some(index) = old_index {
            tracker.remove(index);
        }
        changes.push(change(DocumentChangeType::Removed, doc, old_index, None));
    }
    for doc in next
        .iter()
        .filter(|doc| !before.contains_key(doc.doc.path.as_str()))
    {
        let new_index = insert_sorted(&mut tracker, doc.clone(), compare);
        changes.push(change(
            DocumentChangeType::Added,
            doc,
            None,
            Some(new_index),
        ));
    }
    for doc in next {
        let Some(old) = before.get(doc.doc.path.as_str()) else {
            continue;
        };
        let moved = old.doc.fields != doc.doc.fields;
        if !moved && !(include_metadata_changes && old.pending != doc.pending) {
            continue;
        }
        let old_index = position(&tracker, &doc.doc.path);
        if let Some(index) = old_index {
            tracker.remove(index);
        }
        let new_index = insert_sorted(&mut tracker, doc.clone(), compare);
        changes.push(change(
            DocumentChangeType::Modified,
            doc,
            old_index,
            Some(new_index),
        ));
    }
    changes
}

pub(crate) fn arrange(
    target: &LiveTarget,
    mut docs: Vec<ViewDoc>,
    database_name: &str,
) -> Vec<ViewDoc> {
    let compare = comparator(target, database_name);
    docs.sort_by(|left, right| compare(&left.doc, &right.doc));
    if let Some((limit, last)) = limit_of(target)
        && docs.len() > limit
    {
        if last {
            docs = docs.split_off(docs.len() - limit);
        } else {
            docs.truncate(limit);
        }
    }
    docs
}

pub(crate) struct LiveEngine {
    database_name: String,
    targets: BTreeMap<i64, TargetState>,
    remote: BTreeMap<String, RemoteEntry>,
    batches: Vec<Batch>,
    online: bool,
    unreachable: bool,
}

impl LiveEngine {
    pub(crate) fn new(database_name: &str) -> Self {
        Self {
            database_name: database_name.to_owned(),
            targets: BTreeMap::new(),
            remote: BTreeMap::new(),
            batches: Vec::new(),
            online: true,
            unreachable: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn listen(
        &mut self,
        id: i64,
        target: LiveTarget,
        include_metadata_changes: bool,
    ) -> Outcome {
        self.listen_seeded(id, target, include_metadata_changes, Vec::new())
    }

    pub(crate) fn listen_seeded(
        &mut self,
        id: i64,
        target: LiveTarget,
        include_metadata_changes: bool,
        seeded: Vec<LiveDoc>,
    ) -> Outcome {
        let state = TargetState {
            seeded: seeded
                .into_iter()
                .map(|doc| (doc.path.clone(), doc))
                .collect(),
            target,
            include_metadata_changes,
            current: false,
            resume_token: None,
            members: BTreeSet::new(),
            incoming: None,
            view: None,
            from_cache: true,
            has_pending_writes: false,
        };
        self.targets.insert(id, state);
        self.raise(Some(&[id]))
    }

    pub(crate) fn seed(&mut self, id: i64, docs: Vec<LiveDoc>) -> Outcome {
        match self.targets.get_mut(&id) {
            Some(state) if !state.current => {
                state.seeded = docs
                    .into_iter()
                    .map(|doc| (doc.path.clone(), doc))
                    .collect();
            }
            _ => return Outcome::default(),
        }
        self.raise(Some(&[id]))
    }

    pub(crate) fn unlisten(&mut self, id: i64) -> Outcome {
        self.targets.remove(&id);
        self.prune();
        Outcome::default()
    }

    pub(crate) fn resume_token(&self, id: i64) -> Option<String> {
        self.targets.get(&id)?.resume_token.clone()
    }

    pub(crate) fn sizes(&self) -> EngineSizes {
        EngineSizes {
            targets: self.targets.len(),
            documents: self.remote.len(),
            batches: self.batches.len(),
        }
    }

    pub(crate) fn restart(&mut self) {
        for state in self.targets.values_mut() {
            state.current = false;
        }
    }

    pub(crate) fn overlay(&self, path: &str, doc: Option<LiveDoc>) -> Overlaid {
        let mut doc = doc;
        let mut pending = false;
        for (written, write) in self.batches.iter().flat_map(|batch| &batch.writes) {
            if written == path {
                doc = apply_write(doc, write, path);
                pending = true;
            }
        }
        Overlaid { doc, pending }
    }

    pub(crate) fn written_paths(&self) -> Vec<String> {
        self.batches
            .iter()
            .flat_map(|batch| batch.writes.iter().map(|(path, _)| path.clone()))
            .collect()
    }

    pub(crate) fn set_unreachable(&mut self, unreachable: bool) -> Option<Outcome> {
        if self.unreachable == unreachable {
            return None;
        }
        self.unreachable = unreachable;
        Some(self.raise(None))
    }

    pub(crate) fn change_user(&mut self) -> Outcome {
        self.remote.clear();
        self.batches.clear();
        for state in self.targets.values_mut() {
            state.current = false;
            state.resume_token = None;
            state.members.clear();
            state.incoming = None;
            state.seeded.clear();
        }
        self.raise(None)
    }

    pub(crate) fn replace_batches(&mut self, batches: Vec<(u64, Vec<JsonValue>)>) -> Outcome {
        self.batches = batches
            .into_iter()
            .map(|(id, writes)| Batch {
                id,
                writes: writes
                    .into_iter()
                    .map(|write| (write_path(&write), write))
                    .collect(),
            })
            .collect();
        self.raise(None)
    }

    pub(crate) fn set_online(&mut self, online: bool) -> Outcome {
        self.online = online;
        if !online {
            self.restart();
        }
        self.raise(None)
    }

    pub(crate) fn write(&mut self, id: u64, writes: &[JsonValue]) -> Outcome {
        let writes = writes
            .iter()
            .map(|write| (write_path(write), write.clone()))
            .collect();
        self.batches.push(Batch { id, writes });
        self.raise(None)
    }

    pub(crate) fn acknowledge(&mut self, id: u64, commit_time: Option<&str>) -> Outcome {
        let Some(index) = self.batches.iter().position(|batch| batch.id == id) else {
            return Outcome::default();
        };
        let batch = self.batches.remove(index);
        if !self.targets.is_empty() {
            for (path, write) in batch.writes {
                let base = self.remote.get(&path).and_then(|entry| entry.doc.clone());
                let mut doc = apply_write(base, &write, &path);
                if let (Some(doc), Some(time)) = (doc.as_mut(), commit_time) {
                    doc.update_time = Some(time.to_owned());
                }
                let entry = RemoteEntry {
                    doc,
                    local: true,
                    commit_time: commit_time.map(str::to_owned),
                };
                self.remote.insert(path, entry);
            }
        }
        self.raise(None)
    }

    pub(crate) fn reject(&mut self, id: u64) -> Outcome {
        self.batches.retain(|batch| batch.id != id);
        self.raise(None)
    }

    pub(crate) fn watch(&mut self, message: &JsonValue) -> Outcome {
        if message["targetChange"].is_object() {
            return self.target_change(&message["targetChange"]);
        }
        let mut outcome = Outcome::default();
        if message["documentChange"].is_object() {
            self.document_change(&message["documentChange"]);
        } else if message["documentDelete"].is_object() {
            self.document_gone(&message["documentDelete"], true);
        } else if message["documentRemove"].is_object() {
            self.document_gone(&message["documentRemove"], false);
        } else if message["filter"].is_object() {
            self.existence_filter(&message["filter"], &mut outcome);
        }
        self.prune();
        outcome
    }

    fn target_change(&mut self, change: &JsonValue) -> Outcome {
        let change_type = change["targetChangeType"].as_str().unwrap_or("NO_CHANGE");
        let listed = ids(&change["targetIds"]);
        let known: Vec<i64> = listed
            .iter()
            .copied()
            .filter(|id| self.targets.contains_key(id))
            .collect();
        if let Some(token) = change["resumeToken"].as_str() {
            for (id, state) in &mut self.targets {
                if listed.is_empty() || known.contains(id) {
                    state.resume_token = Some(token.to_owned());
                }
            }
        }
        if change_type == "NO_CHANGE"
            && listed.is_empty()
            && let Some(read_time) = change["readTime"].as_str()
        {
            return self.snapshot(read_time);
        }
        for id in &known {
            let Some(state) = self.targets.get_mut(id) else {
                continue;
            };
            match change_type {
                "CURRENT" => state.current = true,
                "RESET" => {
                    state.incoming = Some(BTreeSet::new());
                    state.current = false;
                }
                _ => {}
            }
        }
        let mut outcome = Outcome::default();
        if change_type == "REMOVE" && change["cause"].is_object() {
            let cause = &change["cause"];
            let message = cause["message"]
                .as_str()
                .unwrap_or("the server ended the listen");
            for id in known {
                outcome.errors.push(LiveError {
                    id,
                    code: code_for_status(&cause["code"]),
                    message: message.to_owned(),
                });
                self.targets.remove(&id);
            }
            self.prune();
        }
        outcome
    }

    fn document_change(&mut self, change: &JsonValue) {
        let Some(doc) = live_doc(&change["document"]) else {
            return;
        };
        let path = doc.path.clone();
        let known = self.remote.get(&path).and_then(|entry| {
            if entry.local {
                entry.commit_time.clone()
            } else {
                entry.doc.as_ref()?.update_time.clone()
            }
        });
        let stale = match (&known, &doc.update_time) {
            (Some(known), Some(time)) => compare_times(time, known).is_lt(),
            _ => false,
        };
        if !stale {
            let entry = RemoteEntry {
                doc: Some(doc),
                local: false,
                commit_time: None,
            };
            self.remote.insert(path.clone(), entry);
        }
        for id in ids(&change["targetIds"]) {
            self.member(id, &path, true);
        }
        for id in ids(&change["removedTargetIds"]) {
            self.member(id, &path, false);
        }
    }

    fn document_gone(&mut self, change: &JsonValue, deleted: bool) {
        let name = change["document"].as_str();
        let path = path_from_name(name).unwrap_or_default().join("/");
        let read_time = change["readTime"].as_str();
        let newer = self.remote.get(&path).is_some_and(|entry| {
            let commit = entry.commit_time.as_deref();
            let after =
                |commit: &str| read_time.is_none_or(|read| compare_times(read, commit).is_lt());
            entry.local && commit.is_some_and(after)
        });
        if deleted && !newer {
            let entry = RemoteEntry {
                doc: None,
                local: false,
                commit_time: None,
            };
            self.remote.insert(path.clone(), entry);
        }
        for id in ids(&change["removedTargetIds"]) {
            self.member(id, &path, false);
        }
    }

    fn member(&mut self, id: i64, path: &str, present: bool) {
        let Some(state) = self.targets.get_mut(&id) else {
            return;
        };
        if present {
            state
                .incoming
                .as_mut()
                .unwrap_or(&mut state.members)
                .insert(path.to_owned());
        } else {
            state.members.remove(path);
            if let Some(incoming) = state.incoming.as_mut() {
                incoming.remove(path);
            }
        }
    }

    fn existence_filter(&mut self, filter: &JsonValue, outcome: &mut Outcome) {
        let Some(id) = filter["targetId"].as_i64() else {
            return;
        };
        let Some(state) = self.targets.get_mut(&id) else {
            return;
        };
        let count = filter["count"].as_u64().unwrap_or(0);
        let known = state.incoming.as_ref().unwrap_or(&state.members).len();
        if u64::try_from(known).is_ok_and(|known| known == count) {
            return;
        }
        state.incoming = Some(BTreeSet::new());
        state.current = false;
        state.resume_token = None;
        outcome.relisten.push(id);
    }

    fn snapshot(&mut self, read_time: &str) -> Outcome {
        for entry in self.remote.values_mut() {
            let reached = |commit: &str| compare_times(commit, read_time).is_le();
            if entry.local && entry.commit_time.as_deref().is_none_or(reached) {
                entry.local = false;
            }
        }
        for state in self.targets.values_mut() {
            if state.current {
                state.seeded.clear();
                if let Some(incoming) = state.incoming.take() {
                    state.members = incoming;
                }
            }
        }
        self.prune();
        self.raise(None)
    }

    fn prune(&mut self) {
        if self.targets.is_empty() {
            self.remote.clear();
            return;
        }
        let used: BTreeSet<String> = self
            .targets
            .values()
            .flat_map(|state| state.members.iter().chain(state.incoming.iter().flatten()))
            .cloned()
            .collect();
        self.remote
            .retain(|path, entry| entry.local || used.contains(path));
    }

    fn view_docs(&self, state: &TargetState) -> Vec<ViewDoc> {
        let mut candidates = BTreeSet::new();
        match &state.target {
            LiveTarget::Document(path) => {
                candidates.insert(path.clone());
            }
            LiveTarget::Query { .. } => {
                candidates.extend(state.members.iter().cloned());
                candidates.extend(state.seeded.keys().cloned());
                let local = self.remote.iter().filter(|(_, entry)| entry.local);
                candidates.extend(local.map(|(path, _)| path.clone()));
                let written = self.batches.iter().flat_map(|batch| &batch.writes);
                candidates.extend(written.map(|(path, _)| path.clone()));
            }
        }
        let mut docs = Vec::new();
        for path in candidates {
            let known = self.remote.get(&path).filter(|entry| {
                entry.local || entry.doc.is_none() || state.members.contains(&path)
            });
            let mut doc = match known {
                Some(entry) => entry.doc.clone(),
                None => state.seeded.get(&path).cloned(),
            };
            let mut pending = false;
            for (written, write) in self.batches.iter().flat_map(|batch| &batch.writes) {
                if *written == path {
                    doc = apply_write(doc, write, &path);
                    pending = true;
                }
            }
            if let Some(doc) = doc
                && matches(&state.target, &doc, &self.database_name)
            {
                docs.push(ViewDoc { doc, pending });
            }
        }
        arrange(&state.target, docs, &self.database_name)
    }

    fn raise(&mut self, only: Option<&[i64]>) -> Outcome {
        let ids: Vec<i64> = match only {
            Some(ids) => ids.to_vec(),
            None => self.targets.keys().copied().collect(),
        };
        let mut outcome = Outcome::default();
        for id in ids {
            if let Some(raised) = self.raise_one(id) {
                outcome.raised.push(raised);
            }
        }
        outcome
    }

    fn raise_one(&mut self, id: i64) -> Option<Raised> {
        let state = self.targets.get(&id)?;
        let docs = self.view_docs(state);
        let from_cache = !(self.online && state.current);
        let has_pending_writes = docs.iter().any(|doc| doc.pending);
        let compare = comparator(&state.target, &self.database_name);
        let online = self.online;
        let unreachable = self.unreachable;
        let state = self.targets.get_mut(&id)?;
        let (changes, initial) = match state.view.take() {
            Some(view) => {
                let include = state.include_metadata_changes;
                (diff(&view, &docs, &compare, include), false)
            }
            None if from_cache && online && !unreachable => return None,
            None => {
                let added = docs
                    .iter()
                    .enumerate()
                    .map(|(index, doc)| change(DocumentChangeType::Added, doc, None, Some(index)))
                    .collect();
                (added, true)
            }
        };
        let metadata_changed =
            from_cache != state.from_cache || has_pending_writes != state.has_pending_writes;
        state.view = Some(docs.clone());
        state.from_cache = from_cache;
        state.has_pending_writes = has_pending_writes;
        let noisy = state.include_metadata_changes && metadata_changed;
        if !initial && changes.is_empty() && !noisy {
            return None;
        }
        Some(Raised {
            id,
            docs,
            changes,
            from_cache,
            has_pending_writes,
        })
    }
}
