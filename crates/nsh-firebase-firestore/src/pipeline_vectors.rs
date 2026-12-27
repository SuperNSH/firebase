use std::{
    cell::RefCell,
    fs,
    future::Future,
    path::Path,
    pin::pin,
    rc::Rc,
    sync::Arc,
    task::{Context, Poll, Waker},
};

use nsh_firebase_core::{FirebaseApp, FirebaseError, FirebaseOptions, initialize_app};
use serde_json::{Value as JsonValue, json};

use crate::{
    bundle::{LoadBundleTaskProgress, TaskState, apply_bundle},
    cache::{BundleRecord, LocalCache, NamedQueryRecord, unchanged},
    codec::fields_to_json,
    expression::Selectable,
    fields,
    firestore::{Firestore, FirestoreSettings, initialize_firestore},
    index_manager::{parse_index_configuration, parse_index_text},
    matcher::{LiveDoc, LiveTarget},
    pipeline::{
        AggregateOptions, DistanceMeasure, FindNearestOptions, Pipeline, PipelineExecuteOptions,
        PipelineSnapshot, SampleOptions, SearchOptions,
    },
    pipelines::{self, *},
    query::{Direction, WhereOp},
    value::{Value, VectorValue},
};

const DATABASE: &str = "projects/demo-nsh/databases/(default)";

fn app() -> Arc<FirebaseApp> {
    initialize_app(FirebaseOptions::demo(), "firestore-advanced").unwrap()
}

fn memory_firestore(name: &str) -> Firestore {
    let settings = FirestoreSettings {
        persistence: Some(false),
        ..FirestoreSettings::default()
    };
    let named = initialize_app(
        FirebaseOptions::demo(),
        &format!("firestore-advanced-{name}"),
    )
    .unwrap();
    initialize_firestore(&named, &settings, None).unwrap()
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

fn poll_once<F: Future>(future: F) -> Poll<F::Output> {
    let mut future = pin!(future);
    future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
}

fn ready<T>(future: impl Future<Output = T>) -> T {
    match poll_once(future) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("the call waited although it needs no network"),
    }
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

fn live_doc(spec: &JsonValue) -> Option<LiveDoc> {
    if spec["missing"] == true {
        return None;
    }
    Some(LiveDoc {
        path: text(&spec["path"]).to_owned(),
        fields: spec["fields"].as_object().cloned().unwrap_or_default(),
        create_time: spec["createTime"].as_str().map(str::to_owned),
        update_time: spec["updateTime"].as_str().map(str::to_owned),
    })
}

fn target(spec: &JsonValue) -> LiveTarget {
    LiveTarget::Query {
        parent: text(&spec["parent"]).to_owned(),
        query: spec["query"].clone(),
        limit_to_last: spec["limitToLast"] == true,
    }
}

fn check_lookup(cache: &LocalCache, spec: &JsonValue, path: &str, name: &str) {
    let found = cache.lookup(path);
    if spec["unknown"] == true {
        assert!(found.is_none(), "{name}: {path} should be unknown");
    } else if spec["missing"] == true {
        assert_eq!(found, Some(None), "{name}: {path} should be missing");
    } else {
        let doc = found
            .flatten()
            .unwrap_or_else(|| panic!("{name}: {path} is not cached"));
        assert_eq!(json!(doc.fields), spec["fields"], "{name}: {path}");
        if let Some(time) = spec.get("updateTime") {
            assert_eq!(json!(doc.update_time), *time, "{name}: {path}");
        }
    }
}

fn record_json(record: Option<&NamedQueryRecord>) -> JsonValue {
    record.map_or(JsonValue::Null, NamedQueryRecord::to_json)
}

#[test]
fn the_cache_remembers_reads_writes_and_queries() {
    for case in list(&vectors("cache.json")["cases"]) {
        let name = text(&case["name"]);
        let mut cache = match case["limit"].as_u64() {
            Some(limit) => LocalCache::with_limit(DATABASE, limit as usize),
            None => LocalCache::new(DATABASE),
        };
        for step in list(&case["steps"]) {
            if let Some(spec) = step.get("remember") {
                cache.remember(text(&spec["path"]), live_doc(spec));
            }
            if let Some(path) = step["lookup"].as_str() {
                check_lookup(&cache, step, path, name);
            }
            if let Some(spec) = step.get("query") {
                let docs = cache.query(&target(spec), &unchanged, &[]);
                let paths: Vec<&str> = docs.iter().map(|view| view.doc.path.as_str()).collect();
                assert_eq!(json!(paths), step["paths"], "{name}");
            }
            if let Some(spec) = step.get("acknowledge") {
                cache.acknowledge(list(&spec["writes"]), spec["commitTime"].as_str());
            }
            if let Some(spec) = step.get("addPending") {
                let id = spec["id"].as_u64().unwrap();
                cache.add_pending(id, list(&spec["writes"]).to_vec());
            }
            if let Some(id) = step["removePending"].as_u64() {
                cache.remove_pending(id);
            }
            if let Some(wanted) = step.get("pendingWrites") {
                assert_eq!(json!(cache.pending_writes()), *wanted, "{name}");
            }
            if let Some(wanted) = step.get("savedWrites") {
                assert_eq!(json!(cache.take_saved_writes()), *wanted, "{name}");
            }
            if let Some(spec) = step.get("saveNamedQuery") {
                cache.save_named_query(NamedQueryRecord::from_json(spec).unwrap());
            }
            if let Some(query) = step["namedQuery"].as_str() {
                assert_eq!(
                    record_json(cache.named_query(query)),
                    step["record"],
                    "{name}"
                );
            }
            if let Some(spec) = step.get("saveBundle") {
                cache.save_bundle(BundleRecord {
                    id: text(&spec["id"]).to_owned(),
                    create_time: spec["createTime"].as_str().map(str::to_owned),
                });
            }
            if let Some(id) = step["bundle"].as_str() {
                let found = cache
                    .bundle(id)
                    .map(|bundle| json!({ "id": bundle.id, "createTime": bundle.create_time }));
                assert_eq!(found.unwrap_or_default(), step["record"], "{name}");
            }
            if step["restore"] == true {
                let saved: JsonValue = serde_json::from_str(&cache.trimmed(usize::MAX)).unwrap();
                cache = LocalCache::new(DATABASE);
                cache.restore(&saved);
            }
            if step["clear"] == true {
                cache.clear();
            }
        }
    }
}

#[test]
fn a_trimmed_cache_drops_the_oldest_documents_first() {
    let mut cache = LocalCache::new(DATABASE);
    for id in ["a", "b", "c"] {
        let doc = LiveDoc {
            path: format!("cities/{id}"),
            fields: Default::default(),
            create_time: None,
            update_time: None,
        };
        cache.remember(&doc.path.clone(), Some(doc));
    }
    let whole = cache.trimmed(usize::MAX);
    let trimmed: JsonValue = serde_json::from_str(&cache.trimmed(whole.len() - 1)).unwrap();
    let paths: Vec<&str> = list(&trimmed["documents"])
        .iter()
        .map(|doc| text(&doc["path"]))
        .collect();
    assert_eq!(paths, ["cities/b", "cities/c"]);
}

fn progress_json(progress: &LoadBundleTaskProgress) -> JsonValue {
    let state = match progress.task_state {
        TaskState::Running => "Running",
        TaskState::Success => "Success",
        TaskState::Error => "Error",
    };
    json!({
        "documentsLoaded": progress.documents_loaded,
        "totalDocuments": progress.total_documents,
        "bytesLoaded": progress.bytes_loaded,
        "totalBytes": progress.total_bytes,
        "taskState": state,
    })
}

#[test]
fn bundles_load_documents_and_named_queries() {
    let firestore = memory_firestore("bundles");
    for case in list(&vectors("bundles.json")["cases"]) {
        let name = text(&case["name"]);
        let mut cache = LocalCache::new(DATABASE);
        for load in list(&case["loads"]) {
            let mut reported = Vec::new();
            let bytes = text(&load["bundle"]).as_bytes();
            let result = apply_bundle(&mut cache, bytes, &mut |progress| {
                reported.push(progress_json(&progress));
            });
            match load["code"].as_str() {
                Some(code) => assert_eq!(result.unwrap_err().code, code, "{name}"),
                None => {
                    result.unwrap();
                    assert_eq!(json!(reported), load["progress"], "{name}");
                }
            }
        }
        for lookup in list(&case["lookups"]) {
            check_lookup(&cache, lookup, text(&lookup["path"]), name);
        }
        for spec in case["namedQueries"].as_array().into_iter().flatten() {
            let record = cache.named_query(text(&spec["name"]));
            if spec["missing"] == true {
                assert!(record.is_none(), "{name}");
                continue;
            }
            let record = record.unwrap();
            let parent: Vec<String> = record
                .parent
                .split('/')
                .skip(5)
                .map(str::to_owned)
                .collect();
            assert_eq!(json!(parent), spec["parent"], "{name}");
            let query = crate::query::Query::from_wire(
                firestore.clone(),
                parent,
                &record.query,
                record.limit_to_last,
            )
            .unwrap();
            let structured = query.structured_query().unwrap();
            assert_eq!(
                comparable(&structured),
                comparable(&spec["structured"]),
                "{name}"
            );
        }
    }
}

#[test]
fn a_loaded_bundle_answers_cache_reads_and_named_queries() {
    let firestore = memory_firestore("bundle-reads");
    let bundle = text(&list(&vectors("bundles.json")["cases"])[0]["loads"][0]["bundle"]).to_owned();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    let progress = ready(
        firestore
            .load_bundle(bundle)
            .on_progress(move |progress| sink.borrow_mut().push(progress.task_state))
            .wait(),
    )
    .unwrap();
    assert_eq!(progress.task_state, TaskState::Success);
    assert_eq!(seen.borrow().first(), Some(&TaskState::Running));
    assert_eq!(seen.borrow().last(), Some(&TaskState::Success));
    let la = ready(firestore.doc("cities/LA").unwrap().get_from_cache()).unwrap();
    assert!(la.exists() && la.metadata().from_cache && !la.metadata().has_pending_writes);
    assert_eq!(la.get("pop").unwrap(), Some(&Value::Integer(400)));
    let gone = ready(firestore.doc("cities/GONE").unwrap().get_from_cache()).unwrap();
    assert!(!gone.exists());
    let unknown = ready(firestore.doc("cities/NOPE").unwrap().get_from_cache()).unwrap_err();
    assert_eq!(unknown.code, "firestore/unavailable");
    let cities = firestore.collection("cities").unwrap();
    let snapshot = ready(cities.get_from_cache()).unwrap();
    let ids: Vec<&str> = snapshot.docs().iter().map(|doc| doc.id()).collect();
    assert_eq!(ids, ["LA", "ZU"]);
    assert!(snapshot.metadata().from_cache);
    let named = ready(firestore.named_query("big-ca")).unwrap().unwrap();
    assert_eq!(named.structured_query().unwrap()["limit"], json!(2));
    assert!(ready(firestore.named_query("nothing")).unwrap().is_none());
    let broken = ready(firestore.load_bundle("12{\"metadata\":").wait()).unwrap_err();
    assert_eq!(broken.code, "core/invalid-argument");
}

#[test]
fn offline_reads_come_from_the_cache_with_waiting_writes() {
    let firestore = memory_firestore("offline-reads");
    firestore.disable_network().unwrap();
    let reference = firestore.doc("cities/SF").unwrap();
    let missing = ready(reference.get()).unwrap_err();
    assert_eq!(missing.code, "firestore/unavailable");
    let data = fields! { "pop" => 9 };
    let write = reference.set(&data);
    assert!(poll_once(write).is_pending());
    let snapshot = ready(reference.get()).unwrap();
    assert!(snapshot.exists() && snapshot.metadata().has_pending_writes);
    let query = firestore
        .collection("cities")
        .unwrap()
        .r#where("pop", WhereOp::GreaterThan, 1)
        .unwrap()
        .order_by("pop", Direction::Desc)
        .unwrap();
    let found = ready(query.get()).unwrap();
    assert_eq!(found.size(), 1);
    assert!(found.metadata().from_cache && found.metadata().has_pending_writes);
}

#[test]
fn a_write_held_outside_an_app_ends_when_the_instance_is_terminated() {
    let firestore = memory_firestore("offline-terminate");
    firestore.disable_network().unwrap();
    let reference = firestore.doc("cities/SF").unwrap();
    let data = fields! { "pop" => 9 };
    let mut write = pin!(reference.set(&data));
    let mut context = Context::from_waker(Waker::noop());
    assert!(write.as_mut().poll(&mut context).is_pending());
    firestore.terminate();
    let Poll::Ready(Err(ended)) = write.as_mut().poll(&mut context) else {
        panic!("the held write did not end");
    };
    assert_eq!(ended.code, "firestore/cancelled");
}

#[test]
fn clear_persistence_needs_an_unused_or_terminated_instance() {
    let firestore = memory_firestore("clear");
    ready(firestore.clear_persistence()).unwrap();
    ready(firestore.doc("a/b").unwrap().get_from_cache()).unwrap_err();
    let busy = ready(firestore.clear_persistence()).unwrap_err();
    assert_eq!(busy.code, "firestore/failed-precondition");
    firestore.terminate();
    ready(firestore.clear_persistence()).unwrap();
}

#[test]
fn index_configuration_is_checked_and_otherwise_ignored() {
    for case in list(&vectors("indexes.json")["cases"]) {
        let name = text(&case["name"]);
        let result = match &case["config"] {
            JsonValue::String(config) => parse_index_text(config),
            config => parse_index_configuration(config),
        };
        match case["code"].as_str() {
            Some(code) => assert_eq!(result.unwrap_err().code, code, "{name}"),
            None => assert_eq!(json!(result.unwrap()), case["count"], "{name}"),
        }
    }
    let firestore = memory_firestore("indexes");
    assert!(firestore.persistent_cache_index_manager().is_none());
    let persistent =
        initialize_firestore(&app(), &FirestoreSettings::default(), Some("indexed")).unwrap();
    let manager = persistent.persistent_cache_index_manager().unwrap();
    ready(manager.enable_index_auto_creation()).unwrap();
    assert!(manager.auto_creation());
    ready(manager.disable_index_auto_creation()).unwrap();
    ready(manager.delete_all_indexes()).unwrap();
    assert!(!manager.auto_creation());
}

fn function_wire(api: &str, fs: &Firestore) -> Result<JsonValue, FirebaseError> {
    match api {
        "abs" => pipelines::abs("x").to_wire(fs),
        "add" => pipelines::add("x", ()).to_wire(fs),
        "and" => pipelines::and([field("x")]).to_wire(fs),
        "arrayAgg" => pipelines::array_agg("x").to_wire(fs),
        "arrayAggDistinct" => pipelines::array_agg_distinct("x").to_wire(fs),
        "arrayConcat" => pipelines::array_concat([field("x")]).to_wire(fs),
        "arrayContains" => pipelines::array_contains("x", ()).to_wire(fs),
        "arrayContainsAll" => pipelines::array_contains_all("x", ()).to_wire(fs),
        "arrayContainsAny" => pipelines::array_contains_any("x", ()).to_wire(fs),
        "arrayFilter" => pipelines::array_filter("x", ()).to_wire(fs),
        "arrayFirst" => pipelines::array_first("x").to_wire(fs),
        "arrayFirstN" => pipelines::array_first_n("x", ()).to_wire(fs),
        "arrayGet" => pipelines::array_get("x", ()).to_wire(fs),
        "arrayIndexOf" => pipelines::array_index_of("x", ()).to_wire(fs),
        "arrayIndexOfAll" => pipelines::array_index_of_all("x", ()).to_wire(fs),
        "arrayLast" => pipelines::array_last("x").to_wire(fs),
        "arrayLastIndexOf" => pipelines::array_last_index_of("x", ()).to_wire(fs),
        "arrayLastN" => pipelines::array_last_n("x", ()).to_wire(fs),
        "arrayLength" => pipelines::array_length("x").to_wire(fs),
        "arrayMaximum" => pipelines::array_maximum("x").to_wire(fs),
        "arrayMaximumN" => pipelines::array_maximum_n("x", ()).to_wire(fs),
        "arrayMinimum" => pipelines::array_minimum("x").to_wire(fs),
        "arrayMinimumN" => pipelines::array_minimum_n("x", ()).to_wire(fs),
        "arraySlice" => pipelines::array_slice("x", ()).to_wire(fs),
        "arraySum" => pipelines::array_sum("x").to_wire(fs),
        "arrayTransform" => pipelines::array_transform("x", ()).to_wire(fs),
        "arrayTransformWithIndex" => pipelines::array_transform_with_index("x", ()).to_wire(fs),
        "average" => pipelines::average("x").to_wire(fs),
        "avg" => pipelines::avg("x").to_wire(fs),
        "byteLength" => pipelines::byte_length("x").to_wire(fs),
        "ceil" => pipelines::ceil("x").to_wire(fs),
        "charLength" => pipelines::char_length("x").to_wire(fs),
        "coalesce" => pipelines::coalesce([field("x")]).to_wire(fs),
        "collectionId" => pipelines::collection_id("x").to_wire(fs),
        "concat" => pipelines::concat([field("x")]).to_wire(fs),
        "conditional" => pipelines::conditional("x", ()).to_wire(fs),
        "cosineDistance" => pipelines::cosine_distance("x", ()).to_wire(fs),
        "count" => pipelines::count("x").to_wire(fs),
        "countAll" => count_all().to_wire(fs),
        "countDistinct" => pipelines::count_distinct("x").to_wire(fs),
        "countIf" => pipelines::count_if("x").to_wire(fs),
        "currentDocument" => pipelines::current_document().to_wire(fs),
        "currentTimestamp" => pipelines::current_timestamp().to_wire(fs),
        "divide" => pipelines::divide("x", ()).to_wire(fs),
        "documentId" => pipelines::document_id("x").to_wire(fs),
        "dotProduct" => pipelines::dot_product("x", ()).to_wire(fs),
        "endsWith" => pipelines::ends_with("x", ()).to_wire(fs),
        "eq" => pipelines::eq("x", ()).to_wire(fs),
        "equal" => pipelines::equal("x", ()).to_wire(fs),
        "equalAny" => pipelines::equal_any("x", ()).to_wire(fs),
        "euclideanDistance" => pipelines::euclidean_distance("x", ()).to_wire(fs),
        "exists" => pipelines::exists("x").to_wire(fs),
        "exp" => pipelines::exp("x").to_wire(fs),
        "first" => pipelines::first("x").to_wire(fs),
        "floor" => pipelines::floor("x").to_wire(fs),
        "geoDistance" => pipelines::geo_distance("x", ()).to_wire(fs),
        "greaterThan" => pipelines::greater_than("x", ()).to_wire(fs),
        "greaterThanOrEqual" => pipelines::greater_than_or_equal("x", ()).to_wire(fs),
        "gt" => pipelines::gt("x", ()).to_wire(fs),
        "gte" => pipelines::gte("x", ()).to_wire(fs),
        "ifAbsent" => pipelines::if_absent("x", ()).to_wire(fs),
        "ifError" => pipelines::if_error("x", ()).to_wire(fs),
        "ifNull" => pipelines::if_null("x", ()).to_wire(fs),
        "isAbsent" => pipelines::is_absent("x").to_wire(fs),
        "isError" => pipelines::is_error("x").to_wire(fs),
        "isType" => pipelines::is_type("x", ()).to_wire(fs),
        "join" => pipelines::join("x", ()).to_wire(fs),
        "last" => pipelines::last("x").to_wire(fs),
        "length" => pipelines::length("x").to_wire(fs),
        "lessThan" => pipelines::less_than("x", ()).to_wire(fs),
        "lessThanOrEqual" => pipelines::less_than_or_equal("x", ()).to_wire(fs),
        "like" => pipelines::like("x", ()).to_wire(fs),
        "ln" => pipelines::ln("x").to_wire(fs),
        "log" => pipelines::log("x", ()).to_wire(fs),
        "log10" => pipelines::log10("x").to_wire(fs),
        "logicalMaximum" => pipelines::logical_maximum([field("x")]).to_wire(fs),
        "logicalMinimum" => pipelines::logical_minimum([field("x")]).to_wire(fs),
        "lt" => pipelines::lt("x", ()).to_wire(fs),
        "lte" => pipelines::lte("x", ()).to_wire(fs),
        "ltrim" => pipelines::ltrim("x").to_wire(fs),
        "mapEntries" => pipelines::map_entries("x").to_wire(fs),
        "mapGet" => pipelines::map_get("x", ()).to_wire(fs),
        "mapKeys" => pipelines::map_keys("x").to_wire(fs),
        "mapMerge" => pipelines::map_merge([field("x")]).to_wire(fs),
        "mapRemove" => pipelines::map_remove("x", ()).to_wire(fs),
        "mapSet" => pipelines::map_set("x", ()).to_wire(fs),
        "mapValues" => pipelines::map_values("x").to_wire(fs),
        "maximum" => pipelines::maximum("x").to_wire(fs),
        "minimum" => pipelines::minimum("x").to_wire(fs),
        "mod" => pipelines::r#mod("x", ()).to_wire(fs),
        "multiply" => pipelines::multiply("x", ()).to_wire(fs),
        "nor" => pipelines::nor([field("x")]).to_wire(fs),
        "not" => pipelines::not("x").to_wire(fs),
        "notEqual" => pipelines::not_equal("x", ()).to_wire(fs),
        "notEqualAny" => pipelines::not_equal_any("x", ()).to_wire(fs),
        "or" => pipelines::or([field("x")]).to_wire(fs),
        "parent" => pipelines::parent("x").to_wire(fs),
        "pow" => pipelines::pow("x", ()).to_wire(fs),
        "rand" => pipelines::rand().to_wire(fs),
        "regexContains" => pipelines::regex_contains("x", ()).to_wire(fs),
        "regexFind" => pipelines::regex_find("x", ()).to_wire(fs),
        "regexFindAll" => pipelines::regex_find_all("x", ()).to_wire(fs),
        "regexMatch" => pipelines::regex_match("x", ()).to_wire(fs),
        "reverse" => pipelines::reverse("x").to_wire(fs),
        "round" => pipelines::round("x").to_wire(fs),
        "rtrim" => pipelines::rtrim("x").to_wire(fs),
        "score" => pipelines::score().to_wire(fs),
        "split" => pipelines::split("x", ()).to_wire(fs),
        "sqrt" => pipelines::sqrt("x").to_wire(fs),
        "startsWith" => pipelines::starts_with("x", ()).to_wire(fs),
        "stringConcat" => pipelines::string_concat([field("x")]).to_wire(fs),
        "stringContains" => pipelines::string_contains("x", ()).to_wire(fs),
        "stringIndexOf" => pipelines::string_index_of("x", ()).to_wire(fs),
        "stringRepeat" => pipelines::string_repeat("x", ()).to_wire(fs),
        "stringReplaceAll" => pipelines::string_replace_all("x", ()).to_wire(fs),
        "stringReplaceOne" => pipelines::string_replace_one("x", ()).to_wire(fs),
        "stringReverse" => pipelines::string_reverse("x").to_wire(fs),
        "substring" => pipelines::substring("x", ()).to_wire(fs),
        "subtract" => pipelines::subtract("x", ()).to_wire(fs),
        "sum" => pipelines::sum("x").to_wire(fs),
        "switchOn" => pipelines::switch_on([field("x")]).to_wire(fs),
        "timestampAdd" => pipelines::timestamp_add("x", ()).to_wire(fs),
        "timestampDiff" => pipelines::timestamp_diff("x", ()).to_wire(fs),
        "timestampExtract" => pipelines::timestamp_extract("x", ()).to_wire(fs),
        "timestampSubtract" => pipelines::timestamp_subtract("x", ()).to_wire(fs),
        "timestampToUnixMicros" => pipelines::timestamp_to_unix_micros("x").to_wire(fs),
        "timestampToUnixMillis" => pipelines::timestamp_to_unix_millis("x").to_wire(fs),
        "timestampToUnixSeconds" => pipelines::timestamp_to_unix_seconds("x").to_wire(fs),
        "timestampTruncate" => pipelines::timestamp_truncate("x", ()).to_wire(fs),
        "toLower" => pipelines::to_lower("x").to_wire(fs),
        "toUpper" => pipelines::to_upper("x").to_wire(fs),
        "trim" => pipelines::trim("x").to_wire(fs),
        "trunc" => pipelines::trunc("x").to_wire(fs),
        "type" => pipelines::r#type("x").to_wire(fs),
        "unixMicrosToTimestamp" => pipelines::unix_micros_to_timestamp("x").to_wire(fs),
        "unixMillisToTimestamp" => pipelines::unix_millis_to_timestamp("x").to_wire(fs),
        "unixSecondsToTimestamp" => pipelines::unix_seconds_to_timestamp("x").to_wire(fs),
        "vectorLength" => pipelines::vector_length("x").to_wire(fs),
        "xor" => pipelines::xor([field("x")]).to_wire(fs),
        other => panic!("no pipeline function {other}"),
    }
}

#[test]
fn pipeline_functions_carry_their_wire_names() {
    let fs = memory_firestore("functions");
    for pair in list(&vectors("pipelines.json")["functions"]) {
        let wire = function_wire(text(&pair[0]), &fs).unwrap();
        assert_eq!(wire["functionValue"]["name"], pair[1], "{}", pair[0]);
    }
}

fn source(fs: &Firestore) -> crate::pipeline::PipelineSource {
    fs.pipeline()
}

fn cities(fs: &Firestore) -> Pipeline {
    source(fs).collection("cities").unwrap()
}

fn built(name: &str, fs: &Firestore) -> Result<JsonValue, FirebaseError> {
    let plain = PipelineExecuteOptions::default();
    let pipeline = match name {
        "collection-where-select" => cities(fs)
            .r#where(field("pop").greater_than(100))
            .select([Selectable::from("name"), field("pop").r#as("people").into()]),
        "collection-group-sort-offset-limit" => source(fs)
            .collection_group("landmarks")?
            .sort([field("pop").descending(), ascending("name")])
            .offset(2)
            .limit(5),
        "database-aggregate" => source(fs).database()?.aggregate_with(AggregateOptions {
            accumulators: vec![count_all().r#as("total"), average("pop").r#as("mean")],
            groups: vec![Selectable::from("state")],
        }),
        "documents-add-remove" => source(fs)
            .documents(&[fs.doc("cities/LA")?, fs.doc("cities/SF")?])?
            .add_fields([add("pop", 1).r#as("next")])
            .remove_fields(["secret"]),
        "distinct" => cities(fs).distinct([
            Selectable::from("state"),
            to_lower("name").r#as("lower").into(),
        ]),
        "find-nearest" => cities(fs).find_nearest(FindNearestOptions {
            field: "embedding".to_owned(),
            vector_value: Value::Vector(VectorValue::new(vec![1.5, 2.5])),
            distance_measure: DistanceMeasure::Cosine,
            limit: Some(3),
            distance_field: Some("distance".to_owned()),
        }),
        "search" => cities(fs).search(SearchOptions {
            query: constant("pizza"),
        }),
        "define" => cities(fs)
            .define([field("pop").multiply(2).r#as("double")])
            .r#where(variable("double").greater_than(10)),
        "replace-with" => cities(fs).replace_with("meta"),
        "sample-documents" => cities(fs).sample(SampleOptions::Documents(10)),
        "sample-percentage" => cities(fs).sample(SampleOptions::Percentage(0.25)),
        "union" => cities(fs).union(&source(fs).collection("towns")?),
        "unnest" => cities(fs).unnest(field("tags").r#as("tag"), Some("index")),
        "raw-stage" => cities(fs).raw_stage(
            "custom",
            [field("a"), constant(1)],
            [("flag".to_owned(), constant(true))],
        ),
        "boolean-logic" => cities(fs).r#where(and([
            equal("state", "CA"),
            or([less_than("pop", 10), not(exists("pop"))]),
            equal_any("kind", vec!["a", "b"]),
        ])),
        "function-arguments" => cities(fs).select([
            conditional(greater_than("pop", 100), ("big", "small")).r#as("size"),
            string_concat([field("name"), constant("!")]).r#as("loud"),
            timestamp_add("at", ("day", 1)).r#as("next"),
            map([("a", field("x")), ("b", constant(1))]).r#as("m"),
            array([field("x"), constant(2)]).r#as("arr"),
        ]),
        "reference-constant" => cities(fs).r#where(equal("ref", fs.doc("cities/LA")?)),
        "create-from-query" => {
            let query = fs
                .collection("cities")?
                .r#where("state", WhereOp::Equal, "CA")?
                .order_by("pop", Direction::Desc)?
                .limit(2)?;
            source(fs).create_from(&query)?
        }
        "create-from-limit-to-last" => {
            let query = fs
                .collection("cities/LA/landmarks")?
                .order_by("pop", Direction::Asc)?
                .limit_to_last(3)?;
            source(fs).create_from(&query)?
        }
        "create-from-collection-group" => {
            source(fs).create_from(&fs.collection_group("landmarks")?)?
        }
        "execute-options" => {
            let options = PipelineExecuteOptions {
                index_mode: Some("recommended".to_owned()),
            };
            return cities(fs).to_request(&options);
        }
        "duplicate-alias" => cities(fs).select([field("a").r#as("x"), field("b").r#as("x")]),
        "empty-sort" => cities(fs).sort([]),
        "percentage-above-one" => cities(fs).sample(SampleOptions::Percentage(1.5)),
        "query-with-cursor" => {
            let query = fs
                .collection("cities")?
                .order_by("pop", Direction::Asc)?
                .start_at(vec![Value::from(1)])?;
            source(fs).create_from(&query)?
        }
        "collection-group-with-slash" => source(fs).collection_group("a/b")?,
        "document-path-of-a-collection" => source(fs).documents(&[fs.doc("cities")?])?,
        other => panic!("no pipeline case {other}"),
    };
    pipeline.to_request(&plain)
}

#[test]
fn pipelines_encode_the_execute_pipeline_request() {
    let fs = memory_firestore("pipelines");
    for case in list(&vectors("pipelines.json")["requests"]) {
        let name = text(&case["name"]);
        let request = built(name, &fs).unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert_eq!(comparable(&request), comparable(&case["request"]), "{name}");
    }
    for case in list(&vectors("pipelines.json")["invalid"]) {
        let name = text(&case["name"]);
        let error = built(name, &fs).unwrap_err();
        assert_eq!(error.code, text(&case["code"]), "{name}");
    }
}

#[test]
fn pipeline_responses_decode_into_results() {
    let fs = memory_firestore("pipeline-results");
    let pipeline = cities(&fs);
    for case in list(&vectors("pipelines.json")["responses"]) {
        let name = text(&case["name"]);
        let result = PipelineSnapshot::from_response(&pipeline, list(&case["response"]));
        if let Some(code) = case["code"].as_str() {
            assert_eq!(result.unwrap_err().code, code, "{name}");
            continue;
        }
        let snapshot = result.unwrap();
        let results: Vec<JsonValue> = snapshot
            .results()
            .iter()
            .map(|result| {
                json!({
                    "path": result.reference().map(|reference| reference.path()),
                    "id": result.id(),
                    "data": fields_to_json(result.data()).unwrap(),
                    "createTime": result.create_time().map(|time| time.to_wire()),
                    "updateTime": result.update_time().map(|time| time.to_wire()),
                })
            })
            .collect();
        assert_eq!(
            comparable(&json!(results)),
            comparable(&case["results"]),
            "{name}"
        );
        let time = snapshot.execution_time().map(|time| time.to_wire());
        assert_eq!(json!(time), case["executionTime"], "{name}");
    }
}

#[test]
fn a_pipeline_of_another_firestore_cannot_join_a_union() {
    let one = memory_firestore("union-one");
    let two = memory_firestore("union-two");
    let joined = cities(&one).union(&cities(&two));
    let error = joined
        .to_request(&PipelineExecuteOptions::default())
        .unwrap_err();
    assert_eq!(error.code, "core/invalid-argument");
}
