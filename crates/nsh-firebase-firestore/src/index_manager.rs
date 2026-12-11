use nsh_firebase_core::FirebaseError;
use serde_json::Value as JsonValue;

use crate::{firestore::Firestore, wire::invalid_argument};

const ORDERS: [&str; 2] = ["ASCENDING", "DESCENDING"];
const ARRAY_CONFIGS: [&str; 1] = ["CONTAINS"];

#[derive(Debug, Clone, PartialEq)]
pub struct PersistentCacheIndexManager {
    firestore: Firestore,
}

impl PersistentCacheIndexManager {
    pub(crate) fn new(firestore: Firestore) -> Self {
        Self { firestore }
    }

    pub fn auto_creation(&self) -> bool {
        self.firestore.index_auto_creation()
    }

    pub async fn enable_index_auto_creation(&self) -> Result<(), FirebaseError> {
        self.firestore.assert_running()?;
        self.firestore.set_index_auto_creation(true);
        Ok(())
    }

    pub async fn disable_index_auto_creation(&self) -> Result<(), FirebaseError> {
        self.firestore.assert_running()?;
        self.firestore.set_index_auto_creation(false);
        Ok(())
    }

    pub async fn delete_all_indexes(&self) -> Result<(), FirebaseError> {
        self.firestore.assert_running()
    }
}

fn is_named(value: &JsonValue) -> bool {
    value.as_str().is_some_and(|text| !text.is_empty())
}

fn one_of(value: &JsonValue, allowed: &[&str]) -> bool {
    value.as_str().is_some_and(|text| allowed.contains(&text))
}

pub(crate) fn parse_index_configuration(configuration: &JsonValue) -> Result<usize, FirebaseError> {
    let Some(config) = configuration.as_object() else {
        return Err(invalid_argument("the index configuration is not an object"));
    };
    let indexes = match config.get("indexes") {
        None => return Ok(0),
        Some(JsonValue::Array(indexes)) => indexes,
        Some(_) => {
            return Err(invalid_argument(
                "the index configuration's indexes are not a list",
            ));
        }
    };
    for index in indexes {
        if !is_named(&index["collectionGroup"]) {
            return Err(invalid_argument("an index needs a collectionGroup"));
        }
        let fields = index["fields"]
            .as_array()
            .filter(|fields| !fields.is_empty());
        let Some(fields) = fields else {
            return Err(invalid_argument("an index needs fields"));
        };
        for field in fields {
            if !is_named(&field["fieldPath"]) {
                return Err(invalid_argument("an index field needs a fieldPath"));
            }
            let ordered = one_of(&field["order"], &ORDERS);
            let contained = one_of(&field["arrayConfig"], &ARRAY_CONFIGS);
            if ordered == contained {
                return Err(invalid_argument(
                    "an index field has an order or an arrayConfig, not both",
                ));
            }
        }
    }
    Ok(indexes.len())
}

pub(crate) fn parse_index_text(configuration: &str) -> Result<usize, FirebaseError> {
    let parsed: JsonValue = serde_json::from_str(configuration)
        .map_err(|_| invalid_argument("the index configuration is not JSON"))?;
    parse_index_configuration(&parsed)
}
