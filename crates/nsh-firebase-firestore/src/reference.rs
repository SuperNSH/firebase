use std::fmt;

use nsh_firebase_core::{FirebaseError, random_bytes};

use crate::{
    converter::WithConverter,
    field_path::FieldPath,
    firestore::Firestore,
    query::Query,
    queue::offline,
    snapshot::{DocumentSnapshot, SnapshotMetadata, StoredDocument},
    value::{Fields, Value},
    wire::UNAVAILABLE,
    write::{Precondition, SetOptions, delete_write, set_write, update_pairs, update_write},
};

#[derive(Clone, PartialEq)]
pub struct DocumentReference {
    firestore: Firestore,
    segments: Vec<String>,
}

impl fmt::Debug for DocumentReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DocumentReference({})", self.path())
    }
}

impl DocumentReference {
    pub(crate) fn new(firestore: Firestore, segments: Vec<String>) -> Self {
        Self {
            firestore,
            segments,
        }
    }

    pub fn firestore(&self) -> &Firestore {
        &self.firestore
    }

    pub fn id(&self) -> &str {
        self.segments.last().map_or("", String::as_str)
    }

    pub fn path(&self) -> String {
        self.segments.join("/")
    }

    pub(crate) fn name(&self) -> String {
        format!(
            "{}/documents/{}",
            self.firestore.database_name(),
            self.path()
        )
    }

    pub fn parent(&self) -> CollectionReference {
        let parent = &self.segments[..self.segments.len().saturating_sub(1)];
        CollectionReference::new(self.firestore.clone(), parent.to_vec())
    }

    pub fn collection(&self, path: &str) -> Result<CollectionReference, FirebaseError> {
        self.firestore
            .collection(&format!("{}/{path}", self.path()))
    }

    pub fn with_converter<C>(&self, converter: C) -> WithConverter<Self, C> {
        WithConverter::new(self.clone(), converter)
    }

    pub async fn get(&self) -> Result<DocumentSnapshot, FirebaseError> {
        if self.firestore.offline() {
            return self.get_from_cache().await;
        }
        match self.get_from_server().await {
            Err(error) if offline(&error) => self.get_from_cache().await.map_err(|_| error),
            result => result,
        }
    }

    pub async fn get_from_server(&self) -> Result<DocumentSnapshot, FirebaseError> {
        let found = self.firestore.lookup(&[self]).await?;
        Ok(DocumentSnapshot::new(
            self.clone(),
            found.into_iter().next().flatten(),
        ))
    }

    pub async fn get_from_cache(&self) -> Result<DocumentSnapshot, FirebaseError> {
        let Some(cached) = self.firestore.cached_document(&self.path())? else {
            return Err(FirebaseError::new(
                UNAVAILABLE,
                "the document is not in the cache",
            ));
        };
        let stored = cached
            .doc
            .map(|doc| StoredDocument::from_live(&doc, &self.firestore))
            .transpose()?;
        let metadata = SnapshotMetadata {
            from_cache: true,
            has_pending_writes: cached.pending,
        };
        Ok(DocumentSnapshot::with_metadata(
            self.clone(),
            stored,
            metadata,
        ))
    }

    pub async fn set(&self, data: &Fields) -> Result<(), FirebaseError> {
        self.set_with(data, &SetOptions::Overwrite).await
    }

    pub async fn set_with(&self, data: &Fields, options: &SetOptions) -> Result<(), FirebaseError> {
        let write = set_write(self, data, options, None)?;
        self.firestore.write(vec![write]).await
    }

    pub async fn update(&self, data: &Fields) -> Result<(), FirebaseError> {
        self.update_fields(&update_pairs(data)?).await
    }

    pub async fn update_fields(&self, data: &[(FieldPath, Value)]) -> Result<(), FirebaseError> {
        let write = update_write(self, data, Precondition::Exists(true))?;
        self.firestore.write(vec![write]).await
    }

    pub async fn delete(&self) -> Result<(), FirebaseError> {
        self.firestore.write(vec![delete_write(self, None)]).await
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CollectionReference {
    query: Query,
    segments: Vec<String>,
}

impl CollectionReference {
    pub(crate) fn new(firestore: Firestore, segments: Vec<String>) -> Self {
        Self {
            query: Query::of_collection(firestore, &segments),
            segments,
        }
    }

    pub fn firestore(&self) -> &Firestore {
        self.query.firestore()
    }

    pub fn id(&self) -> &str {
        self.segments.last().map_or("", String::as_str)
    }

    pub fn path(&self) -> String {
        self.segments.join("/")
    }

    pub fn parent(&self) -> Option<DocumentReference> {
        match self.segments.split_last() {
            Some((_, parent)) if !parent.is_empty() => Some(DocumentReference::new(
                self.firestore().clone(),
                parent.to_vec(),
            )),
            _ => None,
        }
    }

    pub fn doc(&self, path: &str) -> Result<DocumentReference, FirebaseError> {
        self.firestore().doc(&format!("{}/{path}", self.path()))
    }

    pub fn new_doc(&self) -> DocumentReference {
        let mut segments = self.segments.clone();
        segments.push(auto_id());
        DocumentReference::new(self.firestore().clone(), segments)
    }

    pub fn query(&self) -> Query {
        self.query.clone()
    }

    pub async fn add(&self, data: &Fields) -> Result<DocumentReference, FirebaseError> {
        let reference = self.new_doc();
        let write = set_write(
            &reference,
            data,
            &SetOptions::Overwrite,
            Some(Precondition::Exists(false)),
        )?;
        self.firestore().write(vec![write]).await?;
        Ok(reference)
    }

    pub fn with_converter<C>(&self, converter: C) -> WithConverter<Self, C> {
        WithConverter::new(self.clone(), converter)
    }
}

impl std::ops::Deref for CollectionReference {
    type Target = Query;

    fn deref(&self) -> &Query {
        &self.query
    }
}

fn auto_id() -> String {
    const CHARS: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut id = String::with_capacity(20);
    while id.len() < 20 {
        let mut bytes = [0; 40];
        random_bytes(&mut bytes);
        id.extend(
            bytes
                .iter()
                .filter(|byte| **byte < 248)
                .map(|byte| char::from(CHARS[usize::from(*byte) % CHARS.len()]))
                .take(20 - id.len()),
        );
    }
    id
}
