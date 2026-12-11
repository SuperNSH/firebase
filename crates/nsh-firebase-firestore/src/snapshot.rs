use nsh_firebase_core::FirebaseError;
use serde::de::DeserializeOwned;
use serde_json::{Value as JsonValue, json};

use crate::{
    codec::{decode_fields, encode_argument, fields_to_json},
    engine::{Raised, ViewDoc},
    field_path::{FieldPath, IntoFieldPath},
    firestore::Firestore,
    matcher::LiveDoc,
    query::Query,
    reference::DocumentReference,
    value::{Fields, Timestamp, Value},
    wire::{invalid_argument, invalid_data, path_from_name},
};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StoredDocument {
    pub(crate) segments: Vec<String>,
    pub(crate) fields: Fields,
    pub(crate) create_time: Option<Timestamp>,
    pub(crate) update_time: Option<String>,
}

impl StoredDocument {
    pub(crate) fn from_wire(
        document: &JsonValue,
        firestore: &Firestore,
    ) -> Result<Self, FirebaseError> {
        let create_time = match document["createTime"].as_str() {
            Some(time) => Some(Timestamp::from_wire(time)?),
            None => None,
        };
        Ok(Self {
            segments: path_from_name(document["name"].as_str())?,
            fields: decode_fields(&document["fields"], firestore)?,
            create_time,
            update_time: document["updateTime"].as_str().map(str::to_owned),
        })
    }

    pub(crate) fn from_live(doc: &LiveDoc, firestore: &Firestore) -> Result<Self, FirebaseError> {
        let name = format!("{}/documents/{}", firestore.database_name(), doc.path);
        let mut wire = json!({ "name": name, "fields": doc.fields });
        if let Some(time) = &doc.create_time {
            wire["createTime"] = json!(time);
        }
        if let Some(time) = &doc.update_time {
            wire["updateTime"] = json!(time);
        }
        Self::from_wire(&wire, firestore)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SnapshotMetadata {
    pub from_cache: bool,
    pub has_pending_writes: bool,
}

#[derive(Debug, Clone)]
pub struct DocumentSnapshot {
    reference: DocumentReference,
    stored: Option<StoredDocument>,
    metadata: SnapshotMetadata,
}

impl PartialEq for DocumentSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.reference == other.reference && self.data() == other.data()
    }
}

impl DocumentSnapshot {
    pub(crate) fn new(reference: DocumentReference, stored: Option<StoredDocument>) -> Self {
        Self::with_metadata(reference, stored, SnapshotMetadata::default())
    }

    pub(crate) fn with_metadata(
        reference: DocumentReference,
        stored: Option<StoredDocument>,
        metadata: SnapshotMetadata,
    ) -> Self {
        Self {
            reference,
            stored,
            metadata,
        }
    }

    pub fn reference(&self) -> &DocumentReference {
        &self.reference
    }

    pub fn id(&self) -> &str {
        self.reference.id()
    }

    pub fn exists(&self) -> bool {
        self.stored.is_some()
    }

    pub fn metadata(&self) -> SnapshotMetadata {
        self.metadata
    }

    pub fn create_time(&self) -> Option<Timestamp> {
        self.stored.as_ref()?.create_time
    }

    pub fn update_time(&self) -> Option<Timestamp> {
        Timestamp::from_wire(self.stored.as_ref()?.update_time.as_deref()?).ok()
    }

    pub fn data(&self) -> Option<&Fields> {
        self.stored.as_ref().map(|stored| &stored.fields)
    }

    pub fn data_as<T: DeserializeOwned>(&self) -> Result<Option<T>, FirebaseError> {
        let Some(fields) = self.data() else {
            return Ok(None);
        };
        serde_json::from_value(fields_to_json(fields)?)
            .map(Some)
            .map_err(|_| invalid_data("the document does not have the shape of its model"))
    }

    pub fn get(&self, field: impl IntoFieldPath) -> Result<Option<&Value>, FirebaseError> {
        Ok(self.value_at(&field.into_field_path()?))
    }

    pub(crate) fn cursor_value(&self, field: &FieldPath) -> Result<JsonValue, FirebaseError> {
        if !self.exists() {
            return Err(invalid_argument(
                "a query cannot start or end at a document that does not exist",
            ));
        }
        let id = Value::Reference(self.reference.clone());
        let value = if field.is_document_id() {
            &id
        } else {
            self.value_at(field).ok_or_else(|| {
                invalid_argument(format!(
                    "the document of the cursor has no field `{field}`, which the query orders by"
                ))
            })?
        };
        encode_argument(value, Some(self.reference.firestore()))
    }

    fn value_at(&self, field: &FieldPath) -> Option<&Value> {
        let (last, parents) = field.segments().split_last()?;
        let mut fields = self.data()?;
        for segment in parents {
            match fields.get(segment)? {
                Value::Map(inner) => fields = inner,
                _ => return None,
            }
        }
        fields.get(last)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentChangeType {
    Added,
    Removed,
    Modified,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DocumentChange {
    pub change_type: DocumentChangeType,
    pub doc: DocumentSnapshot,
    pub old_index: Option<usize>,
    pub new_index: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuerySnapshot {
    query: Query,
    docs: Vec<DocumentSnapshot>,
    metadata: SnapshotMetadata,
    changes: Option<Vec<DocumentChange>>,
}

impl QuerySnapshot {
    pub(crate) fn new(query: Query, documents: Vec<StoredDocument>) -> Self {
        let docs = documents
            .into_iter()
            .map(|stored| {
                let reference =
                    DocumentReference::new(query.firestore().clone(), stored.segments.clone());
                DocumentSnapshot::new(reference, Some(stored))
            })
            .collect();
        Self {
            query,
            docs,
            metadata: SnapshotMetadata::default(),
            changes: None,
        }
    }

    pub(crate) fn from_live(query: Query, raised: &Raised) -> Result<Self, FirebaseError> {
        let firestore = query.firestore().clone();
        let snapshot = |doc: &ViewDoc| -> Result<DocumentSnapshot, FirebaseError> {
            let stored = StoredDocument::from_live(&doc.doc, &firestore)?;
            let reference = DocumentReference::new(firestore.clone(), stored.segments.clone());
            let metadata = SnapshotMetadata {
                from_cache: raised.from_cache,
                has_pending_writes: doc.pending,
            };
            Ok(DocumentSnapshot::with_metadata(
                reference,
                Some(stored),
                metadata,
            ))
        };
        let docs = raised
            .docs
            .iter()
            .map(&snapshot)
            .collect::<Result<Vec<_>, _>>()?;
        let mut changes = Vec::new();
        for change in &raised.changes {
            changes.push(DocumentChange {
                change_type: change.change_type,
                doc: snapshot(&change.doc)?,
                old_index: change.old_index,
                new_index: change.new_index,
            });
        }
        Ok(Self {
            query,
            docs,
            metadata: SnapshotMetadata {
                from_cache: raised.from_cache,
                has_pending_writes: raised.has_pending_writes,
            },
            changes: Some(changes),
        })
    }

    pub fn query(&self) -> &Query {
        &self.query
    }

    pub fn docs(&self) -> &[DocumentSnapshot] {
        &self.docs
    }

    pub fn size(&self) -> usize {
        self.docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    pub fn metadata(&self) -> SnapshotMetadata {
        self.metadata
    }

    pub fn doc_changes(&self) -> Vec<DocumentChange> {
        if let Some(changes) = &self.changes {
            return changes.clone();
        }
        self.docs
            .iter()
            .enumerate()
            .map(|(index, doc)| DocumentChange {
                change_type: DocumentChangeType::Added,
                doc: doc.clone(),
                old_index: None,
                new_index: Some(index),
            })
            .collect()
    }
}
