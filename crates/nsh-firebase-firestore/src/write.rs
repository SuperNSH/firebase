use nsh_firebase_core::FirebaseError;
use serde_json::{Value as JsonValue, json};

use crate::{
    codec::{ParsedData, parse_set, parse_update},
    field_path::FieldPath,
    firestore::Firestore,
    reference::DocumentReference,
    value::{Fields, Value},
    wire::{Object, invalid_argument},
};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SetOptions {
    #[default]
    Overwrite,
    Merge,
    MergeFields(Vec<FieldPath>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Precondition {
    Exists(bool),
    UpdateTime(String),
}

impl Precondition {
    pub(crate) fn to_wire(&self) -> JsonValue {
        match self {
            Self::Exists(exists) => json!({ "exists": exists }),
            Self::UpdateTime(time) => json!({ "updateTime": time }),
        }
    }
}

fn write(
    reference: &DocumentReference,
    parsed: ParsedData,
    precondition: Option<Precondition>,
) -> JsonValue {
    let mut write = Object::new();
    write.insert(
        "update".to_owned(),
        json!({ "name": reference.name(), "fields": parsed.fields }),
    );
    if let Some(mask) = parsed.mask {
        let paths: Vec<String> = mask.iter().map(ToString::to_string).collect();
        write.insert("updateMask".to_owned(), json!({ "fieldPaths": paths }));
    }
    if !parsed.transforms.is_empty() {
        write.insert("updateTransforms".to_owned(), json!(parsed.transforms));
    }
    if let Some(precondition) = precondition {
        write.insert("currentDocument".to_owned(), precondition.to_wire());
    }
    JsonValue::Object(write)
}

pub(crate) fn set_write(
    reference: &DocumentReference,
    data: &Fields,
    options: &SetOptions,
    precondition: Option<Precondition>,
) -> Result<JsonValue, FirebaseError> {
    let parsed = parse_set(reference.firestore(), data, options)?;
    Ok(write(reference, parsed, precondition))
}

pub(crate) fn update_pairs(data: &Fields) -> Result<Vec<(FieldPath, Value)>, FirebaseError> {
    data.iter()
        .map(|(key, value)| Ok((key.parse()?, value.clone())))
        .collect()
}

pub(crate) fn update_write(
    reference: &DocumentReference,
    data: &[(FieldPath, Value)],
    precondition: Precondition,
) -> Result<JsonValue, FirebaseError> {
    let parsed = parse_update(reference.firestore(), data)?;
    Ok(write(reference, parsed, Some(precondition)))
}

pub(crate) fn delete_write(
    reference: &DocumentReference,
    precondition: Option<Precondition>,
) -> JsonValue {
    let mut write = Object::new();
    write.insert("delete".to_owned(), json!(reference.name()));
    if let Some(precondition) = precondition {
        write.insert("currentDocument".to_owned(), precondition.to_wire());
    }
    JsonValue::Object(write)
}

pub(crate) fn assert_same_firestore(
    firestore: &Firestore,
    reference: &DocumentReference,
) -> Result<(), FirebaseError> {
    if reference.firestore() == firestore {
        return Ok(());
    }
    Err(invalid_argument(
        "the document reference is from another Firestore instance",
    ))
}

#[derive(Debug)]
pub struct WriteBatch {
    firestore: Firestore,
    writes: Vec<JsonValue>,
}

impl WriteBatch {
    pub(crate) fn new(firestore: Firestore) -> Self {
        Self {
            firestore,
            writes: Vec::new(),
        }
    }

    pub fn set(
        &mut self,
        reference: &DocumentReference,
        data: &Fields,
    ) -> Result<&mut Self, FirebaseError> {
        self.set_with(reference, data, &SetOptions::Overwrite)
    }

    pub fn set_with(
        &mut self,
        reference: &DocumentReference,
        data: &Fields,
        options: &SetOptions,
    ) -> Result<&mut Self, FirebaseError> {
        assert_same_firestore(&self.firestore, reference)?;
        self.writes.push(set_write(reference, data, options, None)?);
        Ok(self)
    }

    pub fn update(
        &mut self,
        reference: &DocumentReference,
        data: &Fields,
    ) -> Result<&mut Self, FirebaseError> {
        self.update_fields(reference, &update_pairs(data)?)
    }

    pub fn update_fields(
        &mut self,
        reference: &DocumentReference,
        data: &[(FieldPath, Value)],
    ) -> Result<&mut Self, FirebaseError> {
        assert_same_firestore(&self.firestore, reference)?;
        let write = update_write(reference, data, Precondition::Exists(true))?;
        self.writes.push(write);
        Ok(self)
    }

    pub fn delete(&mut self, reference: &DocumentReference) -> Result<&mut Self, FirebaseError> {
        assert_same_firestore(&self.firestore, reference)?;
        self.writes.push(delete_write(reference, None));
        Ok(self)
    }

    pub async fn commit(self) -> Result<(), FirebaseError> {
        self.firestore.commit(self.writes).await
    }
}
