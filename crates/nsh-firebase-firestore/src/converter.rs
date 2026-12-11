use std::marker::PhantomData;

use nsh_firebase_core::FirebaseError;
use serde::{Serialize, de::DeserializeOwned};

use crate::{
    codec::fields_from_json,
    firestore::Firestore,
    query::Query,
    reference::{CollectionReference, DocumentReference},
    snapshot::DocumentSnapshot,
    value::Fields,
    wire::{invalid_data, invalid_response},
    write::SetOptions,
};

pub trait FirestoreDataConverter {
    type Model;

    fn to_firestore(
        &self,
        firestore: &Firestore,
        model: &Self::Model,
    ) -> Result<Fields, FirebaseError>;

    #[allow(clippy::wrong_self_convention)]
    fn from_firestore(&self, snapshot: &DocumentSnapshot) -> Result<Self::Model, FirebaseError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerdeConverter<T>(PhantomData<T>);

impl<T> SerdeConverter<T> {
    pub fn new() -> Self {
        Self(PhantomData)
    }
}

impl<T> Default for SerdeConverter<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Serialize + DeserializeOwned> FirestoreDataConverter for SerdeConverter<T> {
    type Model = T;

    fn to_firestore(&self, firestore: &Firestore, model: &T) -> Result<Fields, FirebaseError> {
        let json = serde_json::to_value(model)
            .map_err(|_| invalid_data("the model cannot be written as fields"))?;
        fields_from_json(&json, firestore)
    }

    fn from_firestore(&self, snapshot: &DocumentSnapshot) -> Result<T, FirebaseError> {
        snapshot
            .data_as()?
            .ok_or_else(|| invalid_response("the document does not exist"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WithConverter<R, C> {
    reference: R,
    converter: C,
}

impl<R, C> WithConverter<R, C> {
    pub(crate) fn new(reference: R, converter: C) -> Self {
        Self {
            reference,
            converter,
        }
    }

    pub fn reference(&self) -> &R {
        &self.reference
    }
}

impl<C: FirestoreDataConverter> WithConverter<DocumentReference, C> {
    pub async fn get(&self) -> Result<Option<C::Model>, FirebaseError> {
        let snapshot = self.reference.get().await?;
        if !snapshot.exists() {
            return Ok(None);
        }
        self.converter.from_firestore(&snapshot).map(Some)
    }

    pub async fn set(&self, model: &C::Model) -> Result<(), FirebaseError> {
        self.set_with(model, &SetOptions::Overwrite).await
    }

    pub async fn set_with(
        &self,
        model: &C::Model,
        options: &SetOptions,
    ) -> Result<(), FirebaseError> {
        let data = self
            .converter
            .to_firestore(self.reference.firestore(), model)?;
        self.reference.set_with(&data, options).await
    }
}

impl<C: FirestoreDataConverter> WithConverter<Query, C> {
    pub async fn get(&self) -> Result<Vec<C::Model>, FirebaseError> {
        models(&self.reference, &self.converter).await
    }
}

impl<C: FirestoreDataConverter> WithConverter<CollectionReference, C> {
    pub async fn get(&self) -> Result<Vec<C::Model>, FirebaseError> {
        models(&self.reference, &self.converter).await
    }

    pub async fn add(&self, model: &C::Model) -> Result<DocumentReference, FirebaseError> {
        let data = self
            .converter
            .to_firestore(self.reference.firestore(), model)?;
        self.reference.add(&data).await
    }
}

async fn models<C: FirestoreDataConverter>(
    query: &Query,
    converter: &C,
) -> Result<Vec<C::Model>, FirebaseError> {
    let snapshot = query.get().await?;
    snapshot
        .docs()
        .iter()
        .map(|doc| converter.from_firestore(doc))
        .collect()
}
