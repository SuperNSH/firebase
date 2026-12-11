use nsh_firebase_core::FirebaseError;
use serde_json::{Value as JsonValue, json};

use crate::{
    field_path::FieldPath,
    firestore::Firestore,
    reference::DocumentReference,
    value::{
        BYTES_TYPE, Bytes, FieldValue, Fields, GEO_POINT_TYPE, GeoPoint, REFERENCE_TYPE,
        TIMESTAMP_TYPE, Timestamp, VECTOR_TYPE, Value, VectorValue,
    },
    wire::{Object, invalid_argument, invalid_data},
    write::SetOptions,
};

pub(crate) struct ParsedData {
    pub(crate) fields: Object,
    pub(crate) mask: Option<Vec<FieldPath>>,
    pub(crate) transforms: Vec<JsonValue>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Set,
    Merge,
    Update,
    Argument,
}

struct Context<'a> {
    kind: Kind,
    firestore: Option<&'a Firestore>,
    mask: Vec<FieldPath>,
    transforms: Vec<(FieldPath, JsonValue)>,
}

impl<'a> Context<'a> {
    fn new(kind: Kind, firestore: Option<&'a Firestore>) -> Self {
        Self {
            kind,
            firestore,
            mask: Vec::new(),
            transforms: Vec::new(),
        }
    }
}

enum At {
    Root,
    Path(FieldPath),
    Nowhere,
}

impl At {
    fn child(&self, key: &str) -> Self {
        match self {
            Self::Root => Self::Path(FieldPath::root(key)),
            Self::Path(path) => Self::Path(path.child(key)),
            Self::Nowhere => Self::Nowhere,
        }
    }
}

fn is_reserved(name: &str) -> bool {
    name.len() >= 4 && name.starts_with("__") && name.ends_with("__")
}

fn encode_double(value: f64) -> JsonValue {
    if value.is_nan() {
        json!("NaN")
    } else if value.is_infinite() {
        json!(if value > 0.0 { "Infinity" } else { "-Infinity" })
    } else if value == 0.0 && value.is_sign_negative() {
        json!("-0")
    } else {
        json!(value)
    }
}

fn encode_map(fields: &Fields, context: &mut Context, at: &At) -> Result<Object, FirebaseError> {
    if fields.is_empty()
        && let At::Path(path) = at
    {
        context.mask.push(path.clone());
    }
    let mut out = Object::new();
    for (key, value) in fields {
        if key.is_empty() {
            return Err(invalid_data("a field name is empty"));
        }
        if is_reserved(key) {
            return Err(invalid_data(format!(
                "the field name `{key}` begins and ends with __"
            )));
        }
        if let Some(wire) = encode(value, context, &at.child(key), false)? {
            out.insert(key.clone(), wire);
        }
    }
    Ok(out)
}

fn encode(
    value: &Value,
    context: &mut Context,
    at: &At,
    element: bool,
) -> Result<Option<JsonValue>, FirebaseError> {
    if !matches!(value, Value::FieldValue(_) | Value::Map(_))
        && let At::Path(path) = at
    {
        context.mask.push(path.clone());
    }
    Ok(Some(match value {
        Value::FieldValue(sentinel) => {
            add_sentinel(sentinel, context, at)?;
            return Ok(None);
        }
        Value::Map(fields) => {
            let fields = encode_map(fields, context, at)?;
            json!({ "mapValue": { "fields": fields } })
        }
        Value::Null => json!({ "nullValue": "NULL_VALUE" }),
        Value::Boolean(value) => json!({ "booleanValue": value }),
        Value::Integer(value) => json!({ "integerValue": value.wrapping_add(1).to_string() }),
        Value::Double(value) => json!({ "doubleValue": encode_double(*value) }),
        Value::Timestamp(value) => json!({ "timestampValue": value.to_wire() }),
        Value::String(value) => json!({ "stringValue": value }),
        Value::Bytes(value) => json!({ "bytesValue": value.to_base64() }),
        Value::GeoPoint(value) => json!({
            "geoPointValue": { "latitude": value.latitude(), "longitude": value.longitude() }
        }),
        Value::Reference(reference) => {
            if context
                .firestore
                .is_some_and(|known| known.database_name() != reference.firestore().database_name())
            {
                return Err(invalid_argument(
                    "the document reference is for another database",
                ));
            }
            json!({ "referenceValue": reference.name() })
        }
        Value::Array(values) => {
            if element {
                return Err(invalid_data(
                    "an array holds another array; Firestore cannot store that",
                ));
            }
            let mut out = Vec::with_capacity(values.len());
            for value in values {
                out.extend(encode(value, context, &At::Nowhere, true)?);
            }
            json!({ "arrayValue": { "values": out } })
        }
        Value::Vector(vector) => {
            let values: Vec<JsonValue> = vector
                .as_slice()
                .iter()
                .map(|value| json!({ "doubleValue": encode_double(*value) }))
                .collect();
            json!({ "mapValue": { "fields": {
                "__type__": { "stringValue": "__vector__" },
                "value": { "arrayValue": { "values": values } },
            } } })
        }
    }))
}

fn add_sentinel(
    sentinel: &FieldValue,
    context: &mut Context,
    at: &At,
) -> Result<(), FirebaseError> {
    let name = sentinel.name();
    if context.kind == Kind::Argument {
        return Err(invalid_argument(format!(
            "{name}() is only for set and update"
        )));
    }
    let At::Path(path) = at else {
        return Err(invalid_argument(format!(
            "{name}() cannot be inside an array"
        )));
    };
    if *sentinel == FieldValue::Delete {
        return match context.kind {
            Kind::Set => Err(invalid_argument(
                "deleteField() in a set needs { merge: true }",
            )),
            Kind::Update => Err(invalid_argument(
                "deleteField() in an update must be a whole value",
            )),
            _ => {
                context.mask.push(path.clone());
                Ok(())
            }
        };
    }
    let (key, operand) = transform(sentinel, context.firestore)?;
    let mut wire = Object::new();
    wire.insert("fieldPath".to_owned(), json!(path.to_string()));
    wire.insert(key.to_owned(), operand);
    context
        .transforms
        .push((path.clone(), JsonValue::Object(wire)));
    Ok(())
}

fn transform(
    sentinel: &FieldValue,
    firestore: Option<&Firestore>,
) -> Result<(&'static str, JsonValue), FirebaseError> {
    Ok(match sentinel {
        FieldValue::Delete | FieldValue::ServerTimestamp => {
            ("setToServerValue", json!("REQUEST_TIME"))
        }
        FieldValue::ArrayUnion(elements) => (
            "appendMissingElements",
            json!({ "values": encode_elements(elements, firestore)? }),
        ),
        FieldValue::ArrayRemove(elements) => (
            "removeAllFromArray",
            json!({ "values": encode_elements(elements, firestore)? }),
        ),
        FieldValue::Increment(operand) => ("increment", encode_operand(sentinel, operand)?),
        FieldValue::Minimum(operand) => ("minimum", encode_operand(sentinel, operand)?),
        FieldValue::Maximum(operand) => ("maximum", encode_operand(sentinel, operand)?),
    })
}

fn encode_operand(sentinel: &FieldValue, operand: &Value) -> Result<JsonValue, FirebaseError> {
    match operand {
        Value::Integer(_) | Value::Double(_) => encode_value(operand),
        _ => Err(invalid_argument(format!(
            "{}() needs a number",
            sentinel.name()
        ))),
    }
}

fn encode_elements(
    elements: &[Value],
    firestore: Option<&Firestore>,
) -> Result<Vec<JsonValue>, FirebaseError> {
    let mut context = Context::new(Kind::Argument, firestore);
    let mut out = Vec::with_capacity(elements.len());
    for element in elements {
        out.extend(encode(element, &mut context, &At::Nowhere, true)?);
    }
    Ok(out)
}

pub(crate) fn encode_argument(
    value: &Value,
    firestore: Option<&Firestore>,
) -> Result<JsonValue, FirebaseError> {
    let mut context = Context::new(Kind::Argument, firestore);
    let wire = encode(value, &mut context, &At::Nowhere, false)?;
    Ok(wire.unwrap_or_default())
}

pub fn encode_value(value: &Value) -> Result<JsonValue, FirebaseError> {
    encode_argument(value, None)
}

pub(crate) fn parse_set(
    firestore: &Firestore,
    data: &Fields,
    options: &SetOptions,
) -> Result<ParsedData, FirebaseError> {
    let kind = match options {
        SetOptions::Overwrite => Kind::Set,
        SetOptions::Merge | SetOptions::MergeFields(_) => Kind::Merge,
    };
    let mut context = Context::new(kind, Some(firestore));
    let fields = encode_map(data, &mut context, &At::Root)?;
    let Context {
        mask: given,
        mut transforms,
        ..
    } = context;
    let mask = match options {
        SetOptions::Overwrite => None,
        SetOptions::Merge => Some(given),
        SetOptions::MergeFields(mask) => {
            for path in mask {
                let known = given
                    .iter()
                    .chain(transforms.iter().map(|(path, _)| path))
                    .any(|known| path.covers(known));
                if !known {
                    return Err(invalid_argument(format!(
                        "the field `{path}` is in mergeFields and not in the data"
                    )));
                }
            }
            transforms.retain(|(known, _)| mask.iter().any(|path| path.covers(known)));
            Some(mask.clone())
        }
    };
    Ok(ParsedData {
        fields,
        mask,
        transforms: transforms.into_iter().map(|(_, wire)| wire).collect(),
    })
}

fn put(fields: &mut Object, segments: &[String], wire: JsonValue) {
    let Some((first, rest)) = segments.split_first() else {
        return;
    };
    if rest.is_empty() {
        fields.insert(first.clone(), wire);
        return;
    }
    let entry = fields.entry(first.clone()).or_insert(JsonValue::Null);
    if !entry["mapValue"]["fields"].is_object() {
        *entry = json!({ "mapValue": { "fields": {} } });
    }
    if let Some(JsonValue::Object(inner)) = entry.pointer_mut("/mapValue/fields") {
        put(inner, rest, wire);
    }
}

pub(crate) fn parse_update(
    firestore: &Firestore,
    data: &[(FieldPath, Value)],
) -> Result<ParsedData, FirebaseError> {
    let mut fields = Object::new();
    let mut mask = Vec::new();
    let mut context = Context::new(Kind::Update, Some(firestore));
    for (path, value) in data {
        if path.segments().iter().any(|segment| is_reserved(segment)) {
            return Err(invalid_data(format!(
                "the field path `{path}` has a segment that begins and ends with __"
            )));
        }
        if *value == Value::FieldValue(FieldValue::Delete) {
            mask.push(path.clone());
            continue;
        }
        if let Some(wire) = encode(value, &mut context, &At::Path(path.clone()), false)? {
            mask.push(path.clone());
            put(&mut fields, path.segments(), wire);
        }
    }
    Ok(ParsedData {
        fields,
        mask: Some(mask),
        transforms: context
            .transforms
            .into_iter()
            .map(|(_, wire)| wire)
            .collect(),
    })
}

pub fn decode_value(typed: &JsonValue, firestore: &Firestore) -> Result<Value, FirebaseError> {
    let Some((kind, inner)) = typed.as_object().and_then(|entries| entries.iter().next()) else {
        return Err(invalid_data("the value is not a typed value object"));
    };
    Ok(match kind.as_str() {
        "nullValue" => Value::Null,
        "booleanValue" => Value::Boolean(
            inner
                .as_bool()
                .ok_or_else(|| invalid_data("the booleanValue is not a boolean"))?,
        ),
        "integerValue" => Value::Integer(
            inner
                .as_str()
                .and_then(|text| text.parse().ok())
                .ok_or_else(|| invalid_data("the integerValue is not an integer in a string"))?,
        ),
        "doubleValue" => Value::Double(
            decode_double(inner).ok_or_else(|| invalid_data("the doubleValue is not a number"))?,
        ),
        "stringValue" => Value::String(
            inner
                .as_str()
                .ok_or_else(|| invalid_data("the stringValue is not a string"))?
                .to_owned(),
        ),
        "timestampValue" => {
            Value::Timestamp(Timestamp::from_wire(inner.as_str().unwrap_or_default())?)
        }
        "geoPointValue" => {
            let coordinate = |name: &str| match &inner[name] {
                JsonValue::Null if inner.is_object() => Some(0.0),
                value => value.as_f64(),
            };
            let (Some(latitude), Some(longitude)) =
                (coordinate("latitude"), coordinate("longitude"))
            else {
                return Err(invalid_data(
                    "the geoPointValue is not a latitude and a longitude",
                ));
            };
            Value::GeoPoint(GeoPoint::new(latitude, longitude)?)
        }
        "bytesValue" => Value::Bytes(Bytes::from_base64_string(
            inner
                .as_str()
                .ok_or_else(|| invalid_data("the bytesValue is not a string"))?,
        )?),
        "referenceValue" => {
            let path: Vec<String> = inner
                .as_str()
                .unwrap_or_default()
                .split('/')
                .skip(5)
                .map(str::to_owned)
                .collect();
            if path.is_empty() || !path.len().is_multiple_of(2) {
                return Err(invalid_data("the referenceValue does not name a document"));
            }
            Value::Reference(DocumentReference::new(firestore.clone(), path))
        }
        "arrayValue" => Value::Array(decode_array(inner, firestore)?),
        "mapValue" => decode_map(inner, firestore)?,
        other => {
            return Err(invalid_data(format!("the value type `{other}` is unknown")));
        }
    })
}

fn decode_double(inner: &JsonValue) -> Option<f64> {
    match inner {
        JsonValue::Number(number) => number.as_f64(),
        JsonValue::String(text) => match text.as_str() {
            "NaN" => Some(f64::NAN),
            "Infinity" => Some(f64::INFINITY),
            "-Infinity" => Some(f64::NEG_INFINITY),
            text => text.parse().ok().filter(|number: &f64| number.is_finite()),
        },
        _ => None,
    }
}

fn decode_array(inner: &JsonValue, firestore: &Firestore) -> Result<Vec<Value>, FirebaseError> {
    match &inner["values"] {
        JsonValue::Null => Ok(Vec::new()),
        JsonValue::Array(values) => values
            .iter()
            .map(|value| decode_value(value, firestore))
            .collect(),
        _ => Err(invalid_data("the arrayValue's values are not an array")),
    }
}

fn decode_map(inner: &JsonValue, firestore: &Firestore) -> Result<Value, FirebaseError> {
    let fields = &inner["fields"];
    if fields["__type__"]["stringValue"] != "__vector__" {
        return Ok(Value::Map(decode_fields(fields, firestore)?));
    }
    let values = decode_array(&fields["value"]["arrayValue"], firestore)?;
    let numbers: Option<Vec<f64>> = values
        .iter()
        .map(|value| match value {
            Value::Integer(number) => Some(*number as f64),
            Value::Double(number) => Some(*number),
            _ => None,
        })
        .collect();
    numbers
        .map(|numbers| Value::Vector(VectorValue::new(numbers)))
        .ok_or_else(|| invalid_data("a vector holds something that is not a number"))
}

pub(crate) fn decode_fields(
    fields: &JsonValue,
    firestore: &Firestore,
) -> Result<Fields, FirebaseError> {
    match fields {
        JsonValue::Null => Ok(Fields::new()),
        JsonValue::Object(entries) => entries
            .iter()
            .map(|(key, typed)| Ok((key.clone(), decode_value(typed, firestore)?)))
            .collect(),
        _ => Err(invalid_data("the fields of a map are not an object")),
    }
}

pub(crate) fn fields_from_json(
    json: &JsonValue,
    firestore: &Firestore,
) -> Result<Fields, FirebaseError> {
    let entries = json
        .as_object()
        .ok_or_else(|| invalid_argument("the document data must be a JSON object of fields"))?;
    entries
        .iter()
        .map(|(key, value)| Ok((key.clone(), value_from_json(value, firestore)?)))
        .collect()
}

pub(crate) fn value_from_json(
    json: &JsonValue,
    firestore: &Firestore,
) -> Result<Value, FirebaseError> {
    fn typed<T: serde::de::DeserializeOwned>(json: &JsonValue) -> Result<T, FirebaseError> {
        serde_json::from_value(json.clone())
            .map_err(|_| invalid_data("the JSON names a Firestore type and is not one"))
    }
    Ok(match json {
        JsonValue::Null => Value::Null,
        JsonValue::Bool(value) => Value::Boolean(*value),
        JsonValue::Number(number) => match number.as_i64() {
            Some(integer) => Value::Integer(integer),
            None => Value::Double(number.as_f64().unwrap_or(f64::NAN)),
        },
        JsonValue::String(text) => Value::String(text.clone()),
        JsonValue::Array(values) => Value::Array(
            values
                .iter()
                .map(|value| value_from_json(value, firestore))
                .collect::<Result<_, _>>()?,
        ),
        JsonValue::Object(entries) => match entries.get("type").and_then(JsonValue::as_str) {
            Some(TIMESTAMP_TYPE) => Value::Timestamp(typed(json)?),
            Some(GEO_POINT_TYPE) => Value::GeoPoint(typed(json)?),
            Some(BYTES_TYPE) => Value::Bytes(typed(json)?),
            Some(VECTOR_TYPE) => Value::Vector(typed(json)?),
            Some(REFERENCE_TYPE) => {
                let path = json["referencePath"].as_str().unwrap_or_default();
                Value::Reference(firestore.doc(path)?)
            }
            _ => Value::Map(fields_from_json(json, firestore)?),
        },
    })
}

pub(crate) fn fields_to_json(fields: &Fields) -> Result<JsonValue, FirebaseError> {
    let entries: Result<Object, FirebaseError> = fields
        .iter()
        .map(|(key, value)| Ok((key.clone(), value_to_json(value)?)))
        .collect();
    Ok(JsonValue::Object(entries?))
}

fn value_to_json(value: &Value) -> Result<JsonValue, FirebaseError> {
    Ok(match value {
        Value::Null => JsonValue::Null,
        Value::Boolean(value) => json!(value),
        Value::Integer(value) => json!(value),
        Value::Double(value) if value.is_finite() => json!(value),
        Value::Double(_) => {
            return Err(invalid_data(
                "a double that is not finite has no JSON form; read it with doc(path).get()",
            ));
        }
        Value::Timestamp(value) => json!(value),
        Value::String(value) => json!(value),
        Value::Bytes(value) => json!(value),
        Value::GeoPoint(value) => json!(value),
        Value::Vector(value) => json!(value),
        Value::Reference(value) => {
            json!({ "type": REFERENCE_TYPE, "referencePath": value.path() })
        }
        Value::Array(values) => {
            JsonValue::Array(values.iter().map(value_to_json).collect::<Result<_, _>>()?)
        }
        Value::Map(fields) => fields_to_json(fields)?,
        Value::FieldValue(sentinel) => {
            return Err(invalid_argument(format!(
                "{}() is only for set and update",
                sentinel.name()
            )));
        }
    })
}
