use nsh_firebase_core::wire_gen::codes::ai as codes;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue, json};

use crate::{enums::SchemaType, error::AIError};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SchemaParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing)]
    pub nullable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<JsonValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_items: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_items: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximum: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub property_ordering: Option<Vec<String>>,
}

fn fields_of(params: &SchemaParams) -> Map<String, JsonValue> {
    match serde_json::to_value(params) {
        Ok(JsonValue::Object(fields)) => fields,
        _ => Map::new(),
    }
}

fn required_of(
    properties: &Map<String, JsonValue>,
    optional: &[&str],
) -> Result<Vec<String>, AIError> {
    if let Some(unknown) = optional
        .iter()
        .find(|name| !properties.contains_key(**name))
    {
        return Err(AIError::new(
            codes::INVALID_SCHEMA,
            format!("the optional property \"{unknown}\" does not exist"),
        ));
    }
    Ok(properties
        .keys()
        .filter(|name| !optional.contains(&name.as_str()))
        .cloned()
        .collect())
}

fn empty_any_of() -> AIError {
    AIError::new(codes::INVALID_SCHEMA, "anyOf must not be empty")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Schema(JsonValue);

impl Schema {
    pub fn from_json(json: JsonValue) -> Self {
        Self(json)
    }

    pub fn as_json(&self) -> &JsonValue {
        &self.0
    }

    pub fn string(params: &SchemaParams) -> Self {
        Self::typed(Some(SchemaType::String), params, [])
    }

    pub fn enum_string(params: &SchemaParams, values: &[&str]) -> Self {
        Self::typed(Some(SchemaType::String), params, [("enum", json!(values))])
    }

    pub fn integer(params: &SchemaParams) -> Self {
        Self::typed(Some(SchemaType::Integer), params, [])
    }

    pub fn number(params: &SchemaParams) -> Self {
        Self::typed(Some(SchemaType::Number), params, [])
    }

    pub fn boolean(params: &SchemaParams) -> Self {
        Self::typed(Some(SchemaType::Boolean), params, [])
    }

    pub fn array(params: &SchemaParams, items: Schema) -> Self {
        Self::typed(Some(SchemaType::Array), params, [("items", items.0)])
    }

    pub fn object<'a>(
        params: &SchemaParams,
        properties: impl IntoIterator<Item = (&'a str, Schema)>,
        optional_properties: &[&str],
    ) -> Result<Self, AIError> {
        let properties: Map<String, JsonValue> = properties
            .into_iter()
            .map(|(name, schema)| (name.to_owned(), schema.0))
            .collect();
        let required = required_of(&properties, optional_properties)?;
        let mut schema = Self::typed(
            Some(SchemaType::Object),
            params,
            [("properties", JsonValue::Object(properties))],
        );
        if !required.is_empty() {
            schema.0["required"] = json!(required);
        }
        Ok(schema)
    }

    pub fn any_of(params: &SchemaParams, schemas: Vec<Schema>) -> Result<Self, AIError> {
        if schemas.is_empty() {
            return Err(empty_any_of());
        }
        Ok(Self::typed(None, params, [("anyOf", json!(schemas))]))
    }

    fn typed<const N: usize>(
        kind: Option<SchemaType>,
        params: &SchemaParams,
        more: [(&str, JsonValue); N],
    ) -> Self {
        let mut fields = fields_of(params);
        if let Some(kind) = kind {
            fields.insert("type".to_owned(), json!(kind));
        }
        fields.insert("nullable".to_owned(), json!(params.nullable));
        fields.extend(more.map(|(name, value)| (name.to_owned(), value)));
        Self(JsonValue::Object(fields))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JsonSchema(JsonValue);

impl JsonSchema {
    pub fn from_json(json: JsonValue) -> Self {
        Self(json)
    }

    pub fn as_json(&self) -> &JsonValue {
        &self.0
    }

    pub fn string(params: &SchemaParams) -> Self {
        Self::typed(SchemaType::String, params, [])
    }

    pub fn enum_string(params: &SchemaParams, values: &[&str]) -> Self {
        let format = params.format.as_deref().unwrap_or("enum");
        Self::typed(
            SchemaType::String,
            params,
            [("format", json!(format)), ("enum", json!(values))],
        )
    }

    pub fn integer(params: &SchemaParams) -> Self {
        Self::typed(SchemaType::Integer, params, [])
    }

    pub fn number(params: &SchemaParams) -> Self {
        Self::typed(SchemaType::Number, params, [])
    }

    pub fn boolean(params: &SchemaParams) -> Self {
        Self::typed(SchemaType::Boolean, params, [])
    }

    pub fn array(params: &SchemaParams, items: JsonSchema) -> Self {
        Self::typed(SchemaType::Array, params, [("items", items.0)])
    }

    pub fn object<'a>(
        params: &SchemaParams,
        properties: impl IntoIterator<Item = (&'a str, JsonSchema)>,
        optional_properties: &[&str],
    ) -> Result<Self, AIError> {
        let properties: Map<String, JsonValue> = properties
            .into_iter()
            .map(|(name, schema)| (name.to_owned(), schema.0))
            .collect();
        let required = required_of(&properties, optional_properties)?;
        Ok(Self::typed(
            SchemaType::Object,
            params,
            [
                ("properties", JsonValue::Object(properties)),
                ("required", json!(required)),
            ],
        ))
    }

    pub fn any_of(schemas: Vec<JsonSchema>) -> Result<Self, AIError> {
        if schemas.is_empty() {
            return Err(empty_any_of());
        }
        Ok(Self(json!({ "anyOf": schemas })))
    }

    pub fn reference(reference: &str) -> Self {
        Self(json!({ "$ref": reference }))
    }

    pub fn with_defs<'a>(mut self, defs: impl IntoIterator<Item = (&'a str, JsonSchema)>) -> Self {
        let defs: Map<String, JsonValue> = defs
            .into_iter()
            .map(|(name, schema)| (name.to_owned(), schema.0))
            .collect();
        if let JsonValue::Object(fields) = &mut self.0 {
            fields.insert("$defs".to_owned(), JsonValue::Object(defs));
        }
        self
    }

    fn typed<const N: usize>(
        kind: SchemaType,
        params: &SchemaParams,
        more: [(&str, JsonValue); N],
    ) -> Self {
        let mut fields = fields_of(params);
        fields.remove("propertyOrdering");
        let kind = if params.nullable {
            json!([kind, "null"])
        } else {
            json!(kind)
        };
        fields.insert("type".to_owned(), kind);
        fields.extend(more.map(|(name, value)| (name.to_owned(), value)));
        Self(JsonValue::Object(fields))
    }
}
