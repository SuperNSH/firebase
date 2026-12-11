use nsh_firebase_core::FirebaseError;
use serde_json::{Value as JsonValue, json};

use crate::{
    codec::decode_value,
    field_path::{FieldPath, IntoFieldPath},
    query::Query,
    value::{Fields, Value},
    wire::{invalid_argument, invalid_response},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AggregateField {
    Count,
    Sum(FieldPath),
    Average(FieldPath),
}

impl AggregateField {
    pub fn sum(field: impl IntoFieldPath) -> Result<Self, FirebaseError> {
        Ok(Self::Sum(field.into_field_path()?))
    }

    pub fn average(field: impl IntoFieldPath) -> Result<Self, FirebaseError> {
        Ok(Self::Average(field.into_field_path()?))
    }

    fn to_wire(&self, alias: &str) -> JsonValue {
        let operand = |field: &FieldPath| json!({ "field": { "fieldPath": field.to_string() } });
        match self {
            Self::Count => json!({ "alias": alias, "count": {} }),
            Self::Sum(field) => json!({ "alias": alias, "sum": operand(field) }),
            Self::Average(field) => json!({ "alias": alias, "avg": operand(field) }),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AggregateQuery {
    query: Query,
    fields: Vec<(String, AggregateField)>,
}

impl AggregateQuery {
    pub(crate) fn new(query: Query, fields: Vec<(String, AggregateField)>) -> Self {
        Self { query, fields }
    }

    pub fn query(&self) -> &Query {
        &self.query
    }

    pub async fn get(&self) -> Result<AggregateQuerySnapshot, FirebaseError> {
        if self.fields.is_empty() {
            return Err(invalid_argument(
                "an aggregate needs at least one count(), sum() or average()",
            ));
        }
        let aggregations: Vec<JsonValue> = self
            .fields
            .iter()
            .enumerate()
            .map(|(index, (_, field))| field.to_wire(&format!("a{index}")))
            .collect();
        let body = json!({
            "structuredQuery": self.query.structured_query()?,
            "aggregations": aggregations,
        });
        let firestore = self.query.firestore();
        let result = firestore.run_aggregation(self.query.parent(), body).await?;
        let mut data = Fields::new();
        for (index, (alias, _)) in self.fields.iter().enumerate() {
            let value = &result[format!("a{index}")];
            if !value.is_object() {
                return Err(invalid_response(
                    "the aggregation answered without one of its fields",
                ));
            }
            data.insert(alias.clone(), decode_value(value, firestore)?);
        }
        Ok(AggregateQuerySnapshot {
            query: self.query.clone(),
            data,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AggregateQuerySnapshot {
    query: Query,
    data: Fields,
}

impl AggregateQuerySnapshot {
    pub fn query(&self) -> &Query {
        &self.query
    }

    pub fn data(&self) -> &Fields {
        &self.data
    }

    pub fn count(&self) -> Option<i64> {
        match self.data.get("count")? {
            Value::Integer(count) => Some(*count),
            _ => None,
        }
    }
}
