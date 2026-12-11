use std::{fs, path::Path, sync::Arc};

use nsh_firebase_core::{FirebaseApp, FirebaseError, FirebaseOptions, initialize_app};
use serde_json::{Value as JsonValue, json};

use crate::{
    channel::{ChunkParser, forward_body},
    codec::{decode_fields, decode_value, encode_argument},
    engine::{LiveEngine, Outcome, Raised},
    field_path::FieldPath,
    firestore::{Firestore, get_firestore},
    matcher::{LiveDoc, LiveTarget},
    mutation::apply_write,
    order::compare_values,
    query::{Direction, Filter, Query, WhereOp},
    snapshot::{DocumentChangeType, DocumentSnapshot, StoredDocument},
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

const DATABASE: &str = "projects/demo-nsh/databases/(default)";

fn live_target(spec: &JsonValue) -> LiveTarget {
    match spec["document"].as_str() {
        Some(path) => LiveTarget::Document(path.to_owned()),
        None => LiveTarget::Query {
            parent: text(&spec["parent"]).to_owned(),
            query: spec["query"].clone(),
            limit_to_last: spec["limitToLast"] == true,
        },
    }
}

#[test]
fn values_sort_in_the_firestore_order() {
    let vectors = vectors("order.json");
    let groups = list(&vectors["ascending"]);
    assert!(!groups.is_empty());
    for (i, left) in groups.iter().enumerate() {
        for (j, right) in groups.iter().enumerate() {
            for a in list(left) {
                for b in list(right) {
                    assert_eq!(compare_values(a, b), i.cmp(&j), "{a} {b}");
                }
            }
        }
    }
}

#[test]
fn queries_match_and_order_documents_the_way_the_server_does() {
    let vectors = vectors("matching.json");
    for case in list(&vectors["cases"]) {
        let mut engine = LiveEngine::new(DATABASE);
        engine.listen(1, live_target(&case["target"]), false);
        for doc in list(&vectors["docs"]) {
            let name = format!("{DATABASE}/documents/{}", text(&doc["path"]));
            let document = json!({ "name": name, "fields": doc["fields"] });
            engine.watch(&json!({ "documentChange": { "document": document, "targetIds": [1] } }));
        }
        engine
            .watch(&json!({ "targetChange": { "targetChangeType": "CURRENT", "targetIds": [1] } }));
        let outcome =
            engine.watch(&json!({ "targetChange": { "readTime": "2026-01-01T00:00:00Z" } }));
        let paths: Vec<&str> = outcome
            .raised
            .first()
            .map(|raised| {
                raised
                    .docs
                    .iter()
                    .map(|doc| doc.doc.path.as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(json!(paths), case["paths"], "{}", case["name"]);
    }
}

#[test]
fn writes_apply_to_the_local_view() {
    for case in list(&vectors("mutations.json")) {
        let mut doc = case["doc"].as_object().map(|fields| LiveDoc {
            path: "cities/LA".to_owned(),
            fields: fields.clone(),
            create_time: None,
            update_time: None,
        });
        for write in list(&case["writes"]) {
            doc = apply_write(doc, write, "cities/LA");
        }
        let fields = doc.map_or(JsonValue::Null, |doc| JsonValue::Object(doc.fields));
        assert_eq!(
            comparable(&fields),
            comparable(&case["fields"]),
            "{}",
            case["name"]
        );
    }
}

fn index(position: Option<usize>) -> JsonValue {
    position.map_or(json!(-1), |position| json!(position))
}

fn kind(change_type: DocumentChangeType) -> &'static str {
    match change_type {
        DocumentChangeType::Added => "added",
        DocumentChangeType::Removed => "removed",
        DocumentChangeType::Modified => "modified",
    }
}

fn shape(raised: &Raised, expected: &JsonValue) -> JsonValue {
    let docs: Vec<&str> = raised
        .docs
        .iter()
        .map(|doc| doc.doc.path.as_str())
        .collect();
    let pending: Vec<&str> = raised
        .docs
        .iter()
        .filter(|doc| doc.pending)
        .map(|doc| doc.doc.path.as_str())
        .collect();
    let changes: Vec<JsonValue> = raised
        .changes
        .iter()
        .map(|change| {
            let path = &change.doc.doc.path;
            let (old, new) = (index(change.old_index), index(change.new_index));
            json!([kind(change.change_type), path, old, new])
        })
        .collect();
    let mut shaped = json!({
        "id": raised.id,
        "docs": docs,
        "changes": changes,
        "fromCache": raised.from_cache,
        "hasPendingWrites": raised.has_pending_writes,
        "pending": pending,
    });
    if let Some(data) = expected["data"].as_object() {
        let found: serde_json::Map<String, JsonValue> = data
            .keys()
            .map(|path| {
                let doc = raised.docs.iter().find(|doc| doc.doc.path == *path);
                let fields = doc.map_or(JsonValue::Null, |doc| {
                    JsonValue::Object(doc.doc.fields.clone())
                });
                (path.clone(), fields)
            })
            .collect();
        shaped["data"] = JsonValue::Object(found);
    }
    shaped
}

fn step_number(value: &JsonValue) -> u64 {
    value.as_u64().unwrap()
}

fn run(engine: &mut LiveEngine, step: &JsonValue) -> Outcome {
    if step["listen"].is_object() {
        let listen = &step["listen"];
        let target = live_target(&listen["target"]);
        let include = listen["includeMetadataChanges"] == true;
        return engine.listen(listen["id"].as_i64().unwrap(), target, include);
    }
    if let Some(id) = step["unlisten"].as_i64() {
        return engine.unlisten(id);
    }
    if step["watch"].is_object() {
        return engine.watch(&step["watch"]);
    }
    if step["write"].is_object() {
        let batch = step_number(&step["write"]["batch"]);
        return engine.write(batch, list(&step["write"]["writes"]));
    }
    if step["ack"].is_object() {
        let batch = step_number(&step["ack"]["batch"]);
        return engine.acknowledge(batch, step["ack"]["commitTime"].as_str());
    }
    if let Some(batch) = step["reject"].as_u64() {
        return engine.reject(batch);
    }
    if let Some(online) = step["online"].as_bool() {
        return engine.set_online(online);
    }
    if step["sizes"].is_object() {
        let sizes = engine.sizes();
        let found = json!({
            "targets": sizes.targets,
            "documents": sizes.documents,
            "batches": sizes.batches,
        });
        assert_eq!(found, step["sizes"]);
    }
    if step["resumeToken"].is_object() {
        let id = step["resumeToken"]["id"].as_i64().unwrap();
        assert_eq!(json!(engine.resume_token(id)), step["resumeToken"]["token"]);
    }
    Outcome::default()
}

#[test]
fn targets_raise_snapshots_as_the_scenarios_say() {
    let empty = json!([]);
    for scenario in list(&vectors("watch.json")) {
        let mut engine = LiveEngine::new(DATABASE);
        for (number, step) in list(&scenario["steps"]).iter().enumerate() {
            let outcome = run(&mut engine, step);
            let wanted = step.get("raised").unwrap_or(&empty);
            let raised: Vec<JsonValue> = outcome
                .raised
                .iter()
                .enumerate()
                .map(|(position, raised)| shape(raised, &wanted[position]))
                .collect();
            let errors: Vec<JsonValue> = outcome
                .errors
                .iter()
                .map(|error| json!({ "id": error.id, "code": error.code }))
                .collect();
            let found = json!({ "raised": raised, "errors": errors, "relisten": outcome.relisten });
            let expected = json!({
                "raised": wanted,
                "errors": step.get("errors").unwrap_or(&empty),
                "relisten": step.get("relisten").unwrap_or(&empty),
            });
            assert_eq!(found, expected, "{} #{number}", scenario["name"]);
        }
    }
}

#[test]
fn channel_chunks_split_where_their_lengths_say() {
    let vectors = vectors("channel.json");
    for case in list(&vectors["chunks"]) {
        let mut parser = ChunkParser::default();
        let mut arrays = Vec::new();
        let mut failure = None;
        for input in list(&case["input"]) {
            match parser.feed(text(input)) {
                Ok(found) => arrays.extend(found),
                Err(error) => {
                    failure = Some(error.code);
                    break;
                }
            }
        }
        match case["code"].as_str() {
            Some(code) => assert_eq!(failure.as_deref(), Some(code), "{}", case["name"]),
            None => {
                let arrays: Vec<JsonValue> = arrays
                    .into_iter()
                    .map(|(id, payload)| json!([id, payload]))
                    .collect();
                assert_eq!(json!(arrays), case["arrays"], "{}", case["name"]);
            }
        }
    }
}

#[test]
fn forward_channel_bodies_carry_each_message_as_json() {
    for case in list(&vectors("channel.json")["bodies"]) {
        let offset = case["offset"].as_u64().unwrap() as usize;
        let body = forward_body(list(&case["messages"]), offset);
        assert_eq!(body, text(&case["body"]), "{}", case["name"]);
    }
}
