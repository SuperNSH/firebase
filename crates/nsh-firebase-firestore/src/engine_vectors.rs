use std::{fs, path::Path, sync::Arc};

use nsh_firebase_core::{FirebaseApp, FirebaseError, FirebaseOptions, initialize_app};
use serde_json::{Value as JsonValue, json};

use crate::{
    codec::{decode_fields, decode_value, encode_argument},
    field_path::FieldPath,
    firestore::{Firestore, get_firestore},
    query::{Direction, Filter, Query, WhereOp},
    snapshot::{DocumentSnapshot, StoredDocument},
    transaction::Transaction,
    value::{FieldValue, Fields, Value},
    wire::error_for_response,
    write::{Precondition, SetOptions, delete_write, set_write, update_pairs, update_write},
};

fn app() -> Arc<FirebaseApp> {
    initialize_app(FirebaseOptions::demo(), "firestore-vectors").unwrap()
}

fn firestore() -> Firestore {
    get_firestore(&app(), None)
}

fn vectors(name: &str) -> JsonValue {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/engine-vectors/firestore")
        .join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn list(value: &JsonValue) -> &[JsonValue] {
    value.as_array().unwrap()
}

fn text(value: &JsonValue) -> &str {
    value.as_str().unwrap()
}

fn comparable(value: &JsonValue) -> JsonValue {
    match value {
        JsonValue::Number(number) => json!(number.as_f64()),
        JsonValue::Array(items) => items.iter().map(comparable).collect(),
        JsonValue::Object(fields) => fields
            .iter()
            .map(|(key, value)| (key.clone(), comparable(value)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        other => other.clone(),
    }
}

fn check(case: &JsonValue, wanted: &str, result: Result<JsonValue, FirebaseError>) {
    let name = text(&case["name"]);
    match (result, case["code"].as_str()) {
        (Ok(value), None) => {
            assert_eq!(comparable(&value), comparable(&case[wanted]), "{name}");
        }
        (Err(error), Some(code)) => assert_eq!(error.code, code, "{name}"),
        (result, code) => panic!("{name}: {result:?}, wanted {code:?}"),
    }
}

#[test]
fn values_cross_the_wire_unchanged() {
    let firestore = firestore();
    let vectors = vectors("values.json");
    for case in list(&vectors["roundTrip"]) {
        let name = text(&case["name"]);
        let value = decode_value(&case["wire"], &firestore).expect(name);
        let wanted = case.get("encoded").unwrap_or(&case["wire"]);
        let encoded = encode_argument(&value, Some(&firestore)).expect(name);
        assert_eq!(comparable(&encoded), comparable(wanted), "{name}");
    }
}

#[test]
fn values_the_client_does_not_know_are_invalid_data() {
    let firestore = firestore();
    for case in list(&vectors("values.json")["invalid"]) {
        let error = decode_value(&case["wire"], &firestore).unwrap_err();
        assert_eq!(error.code, "firestore/invalid-data", "{}", case["name"]);
    }
}

#[test]
fn a_64_bit_integer_keeps_every_digit() {
    for number in [9_007_199_254_740_993, i64::MAX, i64::MIN] {
        let wire = json!({ "integerValue": number.to_string() });
        let value = decode_value(&wire, &firestore()).unwrap();
        assert_eq!(value, Value::Integer(number));
        assert_eq!(encode_argument(&value, None).unwrap(), wire);
    }
}

#[test]
fn a_whole_double_stays_a_double() {
    assert_eq!(
        encode_argument(&Value::Double(2.0), None).unwrap(),
        json!({ "doubleValue": 2.0 })
    );
}

#[test]
fn field_paths_are_quoted_and_split() {
    let vectors = vectors("field-paths.json");
    for case in list(&vectors["quoting"]) {
        let path = FieldPath::new(list(&case["segments"]).iter().map(text)).unwrap();
        assert_eq!(path.to_string(), text(&case["text"]));
    }
    for case in list(&vectors["dotted"]) {
        let path = text(&case["text"]).parse::<FieldPath>();
        match case.get("segments") {
            Some(segments) => assert_eq!(json!(path.unwrap().segments()), *segments),
            None => assert_eq!(path.unwrap_err().code, "core/invalid-argument"),
        }
    }
}

fn field(spec: &JsonValue) -> Result<FieldPath, FirebaseError> {
    match spec {
        JsonValue::Array(segments) => FieldPath::new(segments.iter().map(text)),
        spec => text(spec).parse(),
    }
}

fn op(name: &str) -> WhereOp {
    let all = [
        WhereOp::Equal,
        WhereOp::LessThan,
        WhereOp::LessThanOrEqual,
        WhereOp::GreaterThan,
        WhereOp::GreaterThanOrEqual,
        WhereOp::NotEqual,
        WhereOp::ArrayContains,
        WhereOp::In,
        WhereOp::NotIn,
        WhereOp::ArrayContainsAny,
    ];
    all.into_iter().find(|op| op.as_client() == name).unwrap()
}

fn filter(step: &JsonValue, firestore: &Firestore) -> Result<Filter, FirebaseError> {
    let inner = || {
        list(&step[1])
            .iter()
            .map(|step| filter(step, firestore))
            .collect::<Result<Vec<_>, _>>()
    };
    Ok(match text(&step[0]) {
        "and" => Filter::and(inner()?),
        "or" => Filter::or(inner()?),
        _ => Filter::field(
            field(&step[1])?,
            op(text(&step[2])),
            decode_value(&step[3], firestore)?,
        )?,
    })
}

fn apply(query: Query, step: &JsonValue, firestore: &Firestore) -> Result<Query, FirebaseError> {
    let values = || -> Result<Vec<Value>, FirebaseError> {
        list(&step[1])
            .iter()
            .map(|value| decode_value(value, firestore))
            .collect()
    };
    let document = || -> Result<DocumentSnapshot, FirebaseError> {
        let reference = firestore.doc(text(&step[1]["path"]))?;
        let stored = StoredDocument {
            segments: Vec::new(),
            fields: decode_fields(&step[1]["fields"], firestore)?,
            create_time: None,
            update_time: None,
        };
        Ok(DocumentSnapshot::new(reference, Some(stored)))
    };
    let count = || step[1].as_u64().unwrap() as u32;
    match text(&step[0]) {
        "orderBy" => {
            let direction = match text(&step[2]) {
                "desc" => Direction::Desc,
                _ => Direction::Asc,
            };
            query.order_by(field(&step[1])?, direction)
        }
        "limit" => query.limit(count()),
        "limitToLast" => query.limit_to_last(count()),
        "startAt" => query.start_at(values()?),
        "startAfter" => query.start_after(values()?),
        "endAt" => query.end_at(values()?),
        "endBefore" => query.end_before(values()?),
        "startAtDocument" => query.start_at_document(&document()?),
        "startAfterDocument" => query.start_after_document(&document()?),
        "endAtDocument" => query.end_at_document(&document()?),
        "endBeforeDocument" => query.end_before_document(&document()?),
        _ => query.where_filter(filter(step, firestore)?),
    }
}

fn structured(case: &JsonValue, firestore: &Firestore) -> Result<JsonValue, FirebaseError> {
    let mut query = match case["group"].as_str() {
        Some(group) => firestore.collection_group(group)?,
        None => firestore.collection(text(&case["collection"]))?.query(),
    };
    for step in list(&case["steps"]) {
        query = apply(query, step, firestore)?;
    }
    query.structured_query()
}

#[test]
fn queries_become_structured_queries() {
    let firestore = firestore();
    for case in list(&vectors("queries.json")) {
        check(case, "query", structured(case, &firestore));
    }
}

fn data(json: &JsonValue, firestore: &Firestore) -> Value {
    let elements = || -> Vec<Value> {
        list(&json["elements"])
            .iter()
            .map(|element| data(element, firestore))
            .collect()
    };
    let operand = || Box::new(data(&json["operand"], firestore));
    match json["sentinel"].as_str() {
        Some("deleteField") => return FieldValue::Delete.into(),
        Some("serverTimestamp") => return FieldValue::ServerTimestamp.into(),
        Some("arrayUnion") => return FieldValue::ArrayUnion(elements()).into(),
        Some("arrayRemove") => return FieldValue::ArrayRemove(elements()).into(),
        Some("increment") => return FieldValue::Increment(operand()).into(),
        Some("minimum") => return FieldValue::Minimum(operand()).into(),
        Some("maximum") => return FieldValue::Maximum(operand()).into(),
        _ => {}
    }
    if let Some(inner) = json.get("mapValue") {
        return fields(&inner["fields"], firestore).into();
    }
    if let Some(values) = json["arrayValue"]["values"].as_array() {
        return Value::Array(values.iter().map(|value| data(value, firestore)).collect());
    }
    decode_value(json, firestore).unwrap()
}

fn fields(json: &JsonValue, firestore: &Firestore) -> Fields {
    json.as_object()
        .unwrap()
        .iter()
        .map(|(key, value)| (key.clone(), data(value, firestore)))
        .collect()
}

fn options(case: &JsonValue) -> Result<SetOptions, FirebaseError> {
    let options = &case["options"];
    if let Some(mask) = options["mergeFields"].as_array() {
        let mask = mask.iter().map(field).collect::<Result<_, _>>()?;
        return Ok(SetOptions::MergeFields(mask));
    }
    Ok(match options["merge"] {
        JsonValue::Bool(true) => SetOptions::Merge,
        _ => SetOptions::Overwrite,
    })
}

fn written(case: &JsonValue, firestore: &Firestore) -> Result<JsonValue, FirebaseError> {
    let reference = firestore.doc(text(&case["path"]))?;
    let write = match text(&case["op"]) {
        "set" => set_write(
            &reference,
            &fields(&case["data"], firestore),
            &options(case)?,
            None,
        )?,
        "update" => {
            let pairs = match case["pairs"].as_array() {
                Some(pairs) => pairs
                    .iter()
                    .map(|pair| Ok((field(&pair[0])?, data(&pair[1], firestore))))
                    .collect::<Result<_, FirebaseError>>()?,
                None => update_pairs(&fields(&case["data"], firestore))?,
            };
            update_write(&reference, &pairs, Precondition::Exists(true))?
        }
        _ => delete_write(&reference, None),
    };
    Ok(json!([write]))
}

#[test]
fn writes_become_commits() {
    let firestore = firestore();
    for case in list(&vectors("writes.json")) {
        check(case, "writes", written(case, &firestore));
    }
}

fn transacted(case: &JsonValue, firestore: &Firestore) -> Result<JsonValue, FirebaseError> {
    let mut transaction = Transaction::new(firestore.clone());
    for read in list(&case["reads"]) {
        let reference = firestore.doc(text(&read[0]))?;
        transaction.record(&reference, read[1].as_str().map(str::to_owned))?;
    }
    for step in list(&case["ops"]) {
        let reference = firestore.doc(text(&step[1]))?;
        match text(&step[0]) {
            "set" => transaction.set(&reference, &fields(&step[2], firestore))?,
            "update" => transaction.update(&reference, &fields(&step[2], firestore))?,
            _ => transaction.delete(&reference)?,
        };
    }
    Ok(JsonValue::Array(transaction.into_writes()))
}

#[test]
fn transactions_commit_with_what_they_read() {
    let firestore = firestore();
    for case in list(&vectors("transactions.json")) {
        check(case, "writes", transacted(case, &firestore));
    }
}

#[test]
fn failures_keep_the_servers_code() {
    for case in list(&vectors("errors.json")) {
        let status = case["status"].as_u64().unwrap() as u16;
        let error = error_for_response(status, text(&case["body"]));
        assert_eq!(error.code, text(&case["code"]), "{}", case["name"]);
        assert_eq!(error.message, text(&case["message"]), "{}", case["name"]);
    }
}
