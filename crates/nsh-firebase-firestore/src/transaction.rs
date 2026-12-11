use std::{collections::BTreeMap, future::Future, pin::pin, task::Poll, time::Duration};

use nsh_core::prelude::timer;
use nsh_firebase_core::{FirebaseError, error::NETWORK, random_bytes};
use serde_json::{Value as JsonValue, json};

use crate::{
    field_path::FieldPath,
    firestore::Firestore,
    reference::DocumentReference,
    snapshot::DocumentSnapshot,
    value::{Fields, Value},
    wire::{
        ABORTED, ALREADY_EXISTS, CANCELLED, DEADLINE_EXCEEDED, FAILED_PRECONDITION, INTERNAL,
        RESOURCE_EXHAUSTED, UNAUTHENTICATED, UNAVAILABLE, UNKNOWN, invalid_argument,
    },
    write::{
        Precondition, SetOptions, assert_same_firestore, delete_write, set_write, update_pairs,
        update_write,
    },
};

const FIRST_DELAY_MS: f64 = 1000.0;
const DELAY_FACTOR: f64 = 1.5;
const MAX_DELAY_MS: f64 = 60_000.0;

const RETRYABLE: [&str; 11] = [
    ABORTED,
    ALREADY_EXISTS,
    CANCELLED,
    DEADLINE_EXCEEDED,
    FAILED_PRECONDITION,
    INTERNAL,
    RESOURCE_EXHAUSTED,
    UNAUTHENTICATED,
    UNAVAILABLE,
    UNKNOWN,
    NETWORK,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransactionOptions {
    pub max_attempts: u32,
    pub timeout: Option<Duration>,
}

impl Default for TransactionOptions {
    fn default() -> Self {
        Self {
            max_attempts: 5,
            timeout: None,
        }
    }
}

struct Version {
    name: String,
    update_time: Option<String>,
    written: bool,
}

impl Version {
    fn precondition(&self) -> Precondition {
        match &self.update_time {
            Some(time) => Precondition::UpdateTime(time.clone()),
            None => Precondition::Exists(false),
        }
    }
}

pub struct Transaction {
    firestore: Firestore,
    versions: BTreeMap<String, Version>,
    writes: Vec<JsonValue>,
}

impl Transaction {
    pub(crate) fn new(firestore: Firestore) -> Self {
        Self {
            firestore,
            versions: BTreeMap::new(),
            writes: Vec::new(),
        }
    }

    pub async fn get(
        &mut self,
        reference: &DocumentReference,
    ) -> Result<DocumentSnapshot, FirebaseError> {
        assert_same_firestore(&self.firestore, reference)?;
        if !self.writes.is_empty() {
            return Err(invalid_argument(
                "a transaction reads every document before it writes the first",
            ));
        }
        let found = self.firestore.lookup(&[reference]).await?;
        let found = found.into_iter().next().flatten();
        let update_time = found.as_ref().and_then(|found| found.update_time.clone());
        self.record(reference, update_time)?;
        Ok(DocumentSnapshot::new(reference.clone(), found))
    }

    pub(crate) fn record(
        &mut self,
        reference: &DocumentReference,
        update_time: Option<String>,
    ) -> Result<(), FirebaseError> {
        let version = Version {
            name: reference.name(),
            update_time,
            written: false,
        };
        let known = self.versions.get(&reference.path());
        if known.is_some_and(|known| known.update_time != version.update_time) {
            return Err(FirebaseError::new(
                ABORTED,
                "a document changed between two reads of the transaction",
            ));
        }
        self.versions.insert(reference.path(), version);
        Ok(())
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
        let precondition = self.precondition(reference)?;
        let write = set_write(reference, data, options, precondition)?;
        Ok(self.add(reference, write))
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
        let precondition = match self.precondition(reference)? {
            Some(Precondition::Exists(_)) => {
                return Err(invalid_argument(
                    "a transaction cannot update a document that does not exist",
                ));
            }
            known => known.unwrap_or(Precondition::Exists(true)),
        };
        let write = update_write(reference, data, precondition)?;
        Ok(self.add(reference, write))
    }

    pub fn delete(&mut self, reference: &DocumentReference) -> Result<&mut Self, FirebaseError> {
        let precondition = self.precondition(reference)?;
        let write = delete_write(reference, precondition);
        Ok(self.add(reference, write))
    }

    fn precondition(
        &self,
        reference: &DocumentReference,
    ) -> Result<Option<Precondition>, FirebaseError> {
        assert_same_firestore(&self.firestore, reference)?;
        Ok(self
            .versions
            .get(&reference.path())
            .filter(|version| !version.written)
            .map(Version::precondition))
    }

    fn add(&mut self, reference: &DocumentReference, write: JsonValue) -> &mut Self {
        if let Some(version) = self.versions.get_mut(&reference.path()) {
            version.written = true;
        }
        self.writes.push(write);
        self
    }

    pub(crate) fn into_writes(self) -> Vec<JsonValue> {
        let mut writes = self.writes;
        for version in self.versions.values().filter(|version| !version.written) {
            writes.push(json!({
                "verify": version.name,
                "currentDocument": version.precondition().to_wire(),
            }));
        }
        writes
    }
}

pub(crate) async fn run_transaction<T>(
    firestore: &Firestore,
    options: TransactionOptions,
    update: impl AsyncFnMut(&mut Transaction) -> Result<T, FirebaseError>,
) -> Result<T, FirebaseError> {
    if options.max_attempts == 0 {
        return Err(invalid_argument("maxAttempts must be at least 1"));
    }
    let attempts = attempt(firestore, options.max_attempts, update);
    match options.timeout {
        None => attempts.await,
        Some(timeout) => within(timeout, attempts).await,
    }
}

async fn attempt<T>(
    firestore: &Firestore,
    max_attempts: u32,
    mut update: impl AsyncFnMut(&mut Transaction) -> Result<T, FirebaseError>,
) -> Result<T, FirebaseError> {
    let mut delay = FIRST_DELAY_MS;
    let mut left = max_attempts;
    loop {
        let mut transaction = Transaction::new(firestore.clone());
        let result = match update(&mut transaction).await {
            Ok(value) => firestore
                .commit(transaction.into_writes())
                .await
                .map(|()| value),
            Err(error) => Err(error),
        };
        left -= 1;
        match result {
            Err(error)
                if left > 0
                    && !firestore.is_terminated()
                    && RETRYABLE.contains(&error.code.as_str()) => {}
            result => return result,
        }
        let mut jitter = [0];
        random_bytes(&mut jitter);
        let factor = 0.5 + f64::from(jitter[0]) / 255.0;
        timer(Duration::from_millis((delay * factor) as u64)).await;
        delay = (delay * DELAY_FACTOR).min(MAX_DELAY_MS);
    }
}

async fn within<T>(
    timeout: Duration,
    work: impl Future<Output = Result<T, FirebaseError>>,
) -> Result<T, FirebaseError> {
    let mut work = pin!(work);
    let mut deadline = pin!(timer(timeout));
    std::future::poll_fn(|cx| {
        if let Poll::Ready(result) = work.as_mut().poll(cx) {
            return Poll::Ready(result);
        }
        deadline.as_mut().poll(cx).map(|()| {
            Err(FirebaseError::new(
                DEADLINE_EXCEEDED,
                format!("the transaction took more than {} ms", timeout.as_millis()),
            ))
        })
    })
    .await
}
