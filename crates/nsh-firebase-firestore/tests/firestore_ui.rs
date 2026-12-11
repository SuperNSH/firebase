use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, SystemTime},
};

use nsh_core::{JsonValue, platform::HttpBody, prelude::*};
use nsh_engine::{Clock, EngineConfig, Network, Root};
use nsh_firebase_core::{FirebaseError, FirebaseOptions, initialize_app};
use nsh_firebase_firestore::{
    AggregateField, Direction, DocSnapshot, FieldPath, FieldValue, Firestore, FirestoreQuery,
    FirestoreSettings, OrderBy, SerdeConverter, Transaction, TransactionOptions, Value,
    WhereFilter, WhereOp, fields, get_firestore, initialize_firestore,
};
use nsh_testing::{Headless, StubNetwork, StubResponse, StubRoute};
use serde::{Deserialize, Serialize};
use serde_json::json;

const DATABASE: &str = "projects/demo-nsh/databases/(default)";
const UPDATED: &str = "2026-01-02T03:04:05.000006Z";

const CASES: [&str; 34] = [
    "set",
    "merge",
    "merge-empty",
    "get",
    "missing",
    "no-database",
    "add",
    "delete",
    "query",
    "denied",
    "bad-path",
    "typed",
    "bad-type",
    "auth",
    "bad-json",
    "snapshot",
    "absent",
    "named-database",
    "settings",
    "update",
    "batch",
    "batch-foreign",
    "last-cities",
    "converted",
    "aggregate",
    "count",
    "transaction",
    "transaction-once",
    "transaction-throws",
    "transaction-slow",
    "transaction-late",
    "transaction-order",
    "terminated",
    "auth-provider",
];

#[derive(Debug, Serialize, Deserialize, PartialEq)]
struct City {
    name: String,
    pop: i64,
}

fn show(snapshot: &DocSnapshot) -> String {
    let data = snapshot
        .data
        .as_ref()
        .map_or("none".to_owned(), JsonValue::to_string);
    format!("exists={} data={data}", snapshot.exists)
}

fn set_data() -> JsonValue {
    json!({
        "done": false,
        "title": "one",
        "count": 3,
        "price": 1.5,
        "tags": ["a", 2],
        "meta": { "deep": 1.5, "ok": true, "note": null },
    })
}

fn pop_of(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Integer(pop)) => *pop,
        _ => -1,
    }
}

async fn run(name: &str) -> Result<String, FirebaseError> {
    let app = initialize_app(FirebaseOptions::demo(), "fs-ui")?;
    let mut options = FirebaseOptions::demo();
    options.project_id = "other-nsh".to_owned();
    let other = initialize_app(options, "fs-other")?;
    let fs = Firestore::new(&app);
    let ok = |_: ()| "ok".to_owned();
    match name {
        "set" => fs.set_doc("ui-todos/one", &set_data(), false).await.map(ok),
        "merge" => {
            let data = json!({ "title": "Merged", "meta": { "deep": 2 } });
            fs.set_doc("ui-todos/one", &data, true).await.map(ok)
        }
        "merge-empty" => fs.set_doc("ui-todos/one", &json!({}), true).await.map(ok),
        "get" => Ok(show(&fs.get_doc("ui-todos/one").await?)),
        "missing" => Ok(show(&fs.get_doc("ui-nowhere/none").await?)),
        "no-database" => Ok(show(&fs.get_doc("ui-lost/x").await?)),
        "add" => fs.add_doc("ui-todos", &json!({ "title": "Added" })).await,
        "delete" => fs.delete_doc("ui-todos/one").await.map(ok),
        "query" => {
            let query = FirestoreQuery {
                collection_path: "ui-cities".to_owned(),
                r#where: Some(WhereFilter {
                    field: "state".to_owned(),
                    op: WhereOp::Equal,
                    value: json!("CA"),
                }),
                order_by: vec![OrderBy {
                    field: "pop".to_owned(),
                    direction: Direction::Desc,
                }],
                limit: Some(2),
            };
            let docs = fs.run_query(&query).await?;
            let ids: Vec<String> = docs.into_iter().map(|doc| doc.id).collect();
            Ok(ids.join(" "))
        }
        "denied" => Ok(show(&fs.get_doc("ui-denied/x").await?)),
        "bad-path" => Ok(show(&fs.get_doc("ui-todos").await?)),
        "bad-json" => Ok(show(&fs.get_doc("ui-badjson/x").await?)),
        "typed" | "bad-type" => {
            let snapshot = fs.doc("ui-typed/x")?.get().await?;
            let kinds: Vec<&str> = snapshot
                .data()
                .into_iter()
                .flatten()
                .map(|(_, value)| match value {
                    Value::Null => "null",
                    Value::Timestamp(_) => "timestamp",
                    Value::Bytes(_) => "bytes",
                    Value::GeoPoint(_) => "geo",
                    Value::Vector(_) => "vector",
                    Value::Reference(_) => "reference",
                    Value::Array(_) => "array",
                    _ => "other",
                })
                .collect();
            Ok(kinds.join(" "))
        }
        "auth" => {
            fs.set_auth_token(Some("tok-1".to_owned()));
            let snapshot = fs.get_doc("ui-auth/a").await;
            fs.set_auth_token(None);
            Ok(show(&snapshot?))
        }
        "auth-provider" => {
            app.set_auth_token_provider(|forced| {
                Box::pin(async move { Ok(Some(if forced { "fresh" } else { "stale" }.to_owned())) })
            });
            let snapshot = fs.get_doc("ui-auth/a").await;
            app.clear_auth_token_provider();
            Ok(show(&snapshot?))
        }
        "snapshot" => {
            let reference = fs.doc("ui-cities/LA")?;
            let snapshot = reference.get().await?;
            let again = fs.collection("ui-cities")?.doc("LA")?.get().await?;
            let inner = reference.collection("b")?;
            Ok(format!(
                "{} {} {:?} {} {} {} {} {} {}",
                snapshot.id(),
                snapshot.exists(),
                snapshot.get("at.name")?,
                snapshot.get("at.gone")?.is_none(),
                snapshot.update_time().map_or(0, |time| time.nanoseconds()),
                snapshot == again,
                reference.parent().path(),
                reference.parent().parent().is_none(),
                inner.parent().is_some_and(|parent| parent == reference),
            ))
        }
        "absent" => {
            let snapshot = fs.doc("ui-cities/Atlantis")?.get().await?;
            Ok(format!("{} {:?}", snapshot.exists(), snapshot.data()))
        }
        "named-database" => {
            let named = get_firestore(&other, Some("eu data"));
            let base = named.rest_base();
            named.use_emulator("127.0.0.1", 18081, None)?;
            let exists = named.doc("c/d")?.get().await?.exists();
            Ok(format!("{base} {exists}"))
        }
        "settings" => {
            let settings = FirestoreSettings {
                host: Some("127.0.0.1:18082".to_owned()),
                ssl: Some(false),
                persistence: None,
            };
            let configured = initialize_firestore(&other, &settings, Some("settings"))?;
            Ok(configured.doc("c/d")?.get().await?.exists().to_string())
        }
        "update" => {
            let seen = [
                ("at.name".parse::<FieldPath>()?, Value::from("x")),
                ("seen".parse()?, FieldValue::ServerTimestamp.into()),
            ];
            fs.doc("ui-cities/LA")?.update_fields(&seen).await.map(ok)
        }
        "batch" => {
            let mut batch = fs.batch();
            batch
                .set(&fs.doc("ui-cities/A")?, &fields! { "n" => 1 })?
                .update(
                    &fs.doc("ui-cities/B")?,
                    &fields! { "n" => FieldValue::increment(2) },
                )?
                .delete(&fs.doc("ui-cities/C")?)?;
            batch.commit().await.map(ok)
        }
        "batch-foreign" => {
            let foreign = Firestore::new(&other).doc("c/d")?;
            fs.batch().delete(&foreign)?;
            Ok("taken".to_owned())
        }
        "last-cities" => {
            let build = || {
                fs.collection("ui-cities")?
                    .r#where("pop", WhereOp::GreaterThan, 1)?
                    .order_by("pop", Direction::Asc)?
                    .limit_to_last(2)
            };
            let query = build()?;
            let snapshot = query.get().await?;
            let ids: Vec<&str> = snapshot.docs().iter().map(|doc| doc.id()).collect();
            Ok(format!(
                "{} {} {:?} {} {}",
                ids.join(" "),
                snapshot.size(),
                snapshot.doc_changes()[1].new_index,
                query == build()?,
                query == build()?.r#where("a", WhereOp::Equal, 1)?
            ))
        }
        "converted" => {
            let cities = fs
                .collection("ui-cities")?
                .with_converter(SerdeConverter::<City>::new());
            let found = cities.get().await?;
            let added = cities
                .add(&City {
                    name: "New".to_owned(),
                    pop: 7,
                })
                .await?;
            Ok(format!("{found:?} {}", added.id().len()))
        }
        "aggregate" => {
            let all = fs
                .collection("ui-cities/LA/parts")?
                .aggregate([
                    ("people".to_owned(), AggregateField::sum("pop")?),
                    ("mean".to_owned(), AggregateField::average("pop")?),
                    ("many".to_owned(), AggregateField::Count),
                ])
                .get()
                .await?;
            Ok(format!("{:?}", all.data()))
        }
        "count" => {
            let count = fs.collection("ui-cities")?.count().get().await?;
            Ok(format!("{:?}", count.count()))
        }
        "transaction" => {
            let reference = fs.doc("ui-cities/LA")?;
            let mut attempts = 0;
            let pop = fs
                .run_transaction(TransactionOptions::default(), async |transaction| {
                    attempts += 1;
                    let pop = pop_of(transaction.get(&reference).await?.get("pop")?);
                    transaction.update(&reference, &fields! { "pop" => pop + 1 })?;
                    Ok(pop)
                })
                .await?;
            Ok(format!("{pop} after {attempts}"))
        }
        "transaction-once" => {
            let reference = fs.doc("ui-cities/LA")?;
            let options = TransactionOptions {
                max_attempts: 1,
                ..TransactionOptions::default()
            };
            fs.run_transaction(options, async |transaction| {
                transaction.delete(&reference)?;
                Ok(())
            })
            .await
            .map(ok)
        }
        "transaction-throws" => fs
            .run_transaction(TransactionOptions::default(), async |_| {
                Err(FirebaseError::new("app/mine", "mine"))
            })
            .await
            .map(ok),
        "transaction-slow" => {
            let options = TransactionOptions {
                timeout: Some(Duration::from_secs(2)),
                ..TransactionOptions::default()
            };
            fs.run_transaction(options, async |_| std::future::pending().await)
                .await
                .map(ok)
        }
        "transaction-late" => {
            let options = TransactionOptions {
                timeout: Some(Duration::from_millis(400)),
                ..TransactionOptions::default()
            };
            let mut attempts = 0;
            let again = async |_: &mut Transaction| {
                attempts += 1;
                Err::<(), _>(FirebaseError::new("firestore/aborted", "again"))
            };
            let code = fs.run_transaction(options, again).await.unwrap_err().code;
            timer(Duration::from_secs(3)).await;
            Ok(format!("{code} {attempts}"))
        }
        "transaction-order" => {
            let reference = fs.doc("ui-cities/LA")?;
            fs.run_transaction(TransactionOptions::default(), async |transaction| {
                transaction.delete(&reference)?;
                transaction.get(&reference).await.map(|_| ())
            })
            .await
            .map(ok)
        }
        "terminated" => {
            let closing = get_firestore(&app, Some("closing"));
            closing.terminate();
            let reopened = get_firestore(&app, Some("closing")) != closing;
            let code = closing.doc("a/b")?.get().await.unwrap_err().code;
            Ok(format!("{reopened} {code}"))
        }
        name => panic!("no case {name}"),
    }
}

#[component]
fn FirestoreApp() -> impl IntoElement {
    let line = signal("ready".to_owned());
    view()
        .flex_1()
        .child(text(move || line.get()))
        .children(CASES.map(|name| {
            view()
                .test_id(name)
                .on_press(move || {
                    spawn(async move {
                        match run(name).await {
                            Ok(said) => line.set(format!("{name}: {said}")),
                            Err(error) => line.set(format!("{name}: {error}")),
                        }
                    });
                })
                .child(text(name))
        }))
}

fn root() -> String {
    format!("http://127.0.0.1:18080/v1/{DATABASE}/documents")
}

fn commit_url() -> String {
    format!("POST {}:commit", root())
}

fn lookup_url() -> String {
    format!("POST {}:batchGet", root())
}

fn name_of(path: &str) -> String {
    format!("{DATABASE}/documents/{path}")
}

fn reply(status: u16, body: impl Into<Vec<u8>>) -> StubResponse {
    let mut response = StubResponse::default();
    response.status = status;
    response.body = body.into();
    response
}

fn refused(status: u16, code: &str, message: &str) -> StubResponse {
    let body = json!({ "error": { "code": status, "message": message, "status": code } });
    reply(status, body.to_string())
}

fn answers(url: impl Into<String>, body: JsonValue) -> (String, StubRoute) {
    (url.into(), reply(200, body.to_string()).into())
}

fn found(path: &str, fields: JsonValue) -> JsonValue {
    json!([{ "found": {
        "name": name_of(path), "fields": fields, "createTime": UPDATED, "updateTime": UPDATED
    } }])
}

struct Run {
    app: Headless,
    network: Arc<StubNetwork>,
}

impl Run {
    fn with(routes: Vec<(String, StubRoute)>) -> Self {
        let network = Arc::new(StubNetwork::new(routes));
        let mut config = EngineConfig::new(Root::of::<FirestoreApp>());
        config.clock = Clock::manual(SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000));
        config.network = Some(Arc::clone(&network) as Arc<dyn Network>);
        let mut app = Headless::start(config).unwrap();
        app.wait_for("text:ready").unwrap();
        Self { app, network }
    }

    fn says(&mut self, name: &str, line: &str) {
        self.app.press(&format!("id:{name}")).unwrap();
        self.app.wait_for(&format!("text:{name}: {line}")).unwrap();
    }

    fn says_like(&mut self, name: &str, pattern: &str) {
        self.app.press(&format!("id:{name}")).unwrap();
        self.app
            .wait_for(&format!("text:/^{name}: {pattern}/"))
            .unwrap();
    }

    fn sent(&self, verb: &str) -> Vec<JsonValue> {
        self.network
            .requests()
            .iter()
            .filter(|request| request.url.ends_with(verb))
            .map(|request| match &request.body {
                HttpBody::Bytes(bytes) => serde_json::from_slice(bytes).unwrap(),
                other => panic!("the request carried {other:?}"),
            })
            .collect()
    }

    fn header(&self, index: usize, wanted: &str) -> Option<String> {
        self.network.requests()[index]
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
            .map(|(_, value)| value.clone())
    }

    fn requests(&self) -> usize {
        self.network.requests().len()
    }
}

#[test]
fn set_doc_commits_the_typed_fields() {
    let mut run = Run::with(vec![answers(commit_url(), json!({}))]);
    run.says("set", "ok");
    assert_eq!(
        run.header(0, "content-type").as_deref(),
        Some("application/json")
    );
    assert_eq!(
        run.sent(":commit"),
        [json!({ "writes": [{ "update": {
            "name": name_of("ui-todos/one"),
            "fields": {
                "done": { "booleanValue": false },
                "title": { "stringValue": "one" },
                "count": { "integerValue": "3" },
                "price": { "doubleValue": 1.5 },
                "tags": { "arrayValue": { "values": [{ "stringValue": "a" }, { "integerValue": "2" }] } },
                "meta": { "mapValue": { "fields": {
                    "deep": { "doubleValue": 1.5 },
                    "ok": { "booleanValue": true },
                    "note": { "nullValue": "NULL_VALUE" },
                } } },
            },
        } }] })]
    );
}

#[test]
fn a_merge_masks_the_leaves_and_an_empty_merge_is_sent() {
    let mut run = Run::with(vec![answers(commit_url(), json!({}))]);
    run.says("merge", "ok");
    run.says("merge-empty", "ok");
    let sent = run.sent(":commit");
    let mut mask: Vec<&str> = sent[0]["writes"][0]["updateMask"]["fieldPaths"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(JsonValue::as_str)
        .collect();
    mask.sort_unstable();
    assert_eq!(mask, ["meta.deep", "title"]);
    assert_eq!(
        sent[1]["writes"][0]["updateMask"],
        json!({ "fieldPaths": [] })
    );
}

#[test]
fn get_doc_reads_a_document_and_a_missing_one_exists_not() {
    let mut run = Run::with(vec![
        answers(
            format!("GET {}/ui-todos/one", root()),
            json!({ "name": name_of("ui-todos/one"), "fields": { "n": { "integerValue": "3" } } }),
        ),
        (
            format!("GET {}/ui-nowhere/none", root()),
            refused(404, "NOT_FOUND", "Document not found.").into(),
        ),
        (
            format!("GET {}/ui-lost/x", root()),
            refused(
                404,
                "NOT_FOUND",
                "The database (default) does not exist for project demo-nsh",
            )
            .into(),
        ),
    ]);
    run.says("get", r#"exists=true data={"n":3}"#);
    run.says("missing", "exists=false data=none");
    run.says_like("no-database", r"firestore\/not-found");
}

#[test]
fn add_doc_commits_under_an_id_of_its_own_which_must_be_new() {
    let mut run = Run::with(vec![answers(commit_url(), json!({}))]);
    run.says_like("add", "[A-Za-z0-9]{20}$");
    let write = &run.sent(":commit")[0]["writes"][0];
    assert_eq!(write["currentDocument"], json!({ "exists": false }));
}

#[test]
fn delete_doc_commits_a_delete() {
    let mut run = Run::with(vec![answers(commit_url(), json!({}))]);
    run.says("delete", "ok");
    assert_eq!(
        run.sent(":commit"),
        [json!({ "writes": [{ "delete": name_of("ui-todos/one") }] })]
    );
}

#[test]
fn run_query_posts_the_structured_query() {
    let mut run = Run::with(vec![answers(
        format!("POST {}:runQuery", root()),
        json!([
            { "document": { "name": name_of("ui-cities/A") } },
            { "document": { "name": name_of("ui-cities/B") } },
            { "readTime": UPDATED },
        ]),
    )]);
    run.says("query", "A B");
    assert_eq!(
        run.sent(":runQuery"),
        [json!({ "structuredQuery": {
            "from": [{ "collectionId": "ui-cities" }],
            "where": { "fieldFilter": {
                "field": { "fieldPath": "state" }, "op": "EQUAL", "value": { "stringValue": "CA" }
            } },
            "orderBy": [{ "field": { "fieldPath": "pop" }, "direction": "DESCENDING" }],
            "limit": 2,
        } })]
    );
}

#[test]
fn failures_keep_their_codes() {
    let mut run = Run::with(vec![
        (
            format!("GET {}/ui-denied/x", root()),
            refused(
                403,
                "PERMISSION_DENIED",
                "Missing or insufficient permissions.",
            )
            .into(),
        ),
        (
            format!("GET {}/ui-badjson/x", root()),
            reply(200, "not-json").into(),
        ),
    ]);
    run.says(
        "denied",
        "firestore/permission-denied: Missing or insufficient permissions. (403)",
    );
    run.says(
        "bad-json",
        "firestore/invalid-response: the server sent a body that is not JSON",
    );
}

#[test]
fn bad_arguments_are_refused_before_any_request() {
    let mut run = Run::with(Vec::new());
    run.says(
        "bad-path",
        "core/invalid-argument: not a document path: `ui-todos` must name collection/document pairs (an even segment count)",
    );
    run.says(
        "transaction-order",
        "core/invalid-argument: a transaction reads every document before it writes the first",
    );
    run.says_like("batch-foreign", r"core\/invalid-argument");
    run.says("terminated", "true firestore/failed-precondition");
    assert_eq!(run.requests(), 0);
}

#[test]
fn the_auth_token_rides_as_the_bearer() {
    let mut run = Run::with(vec![answers(
        format!("GET {}/ui-auth/a", root()),
        json!({ "name": name_of("ui-auth/a"), "fields": { "ok": { "booleanValue": true } } }),
    )]);
    run.says("auth", r#"exists=true data={"ok":true}"#);
    assert_eq!(
        run.header(0, "authorization").as_deref(),
        Some("Bearer tok-1")
    );
}

#[test]
fn a_refused_token_of_the_app_is_renewed_once() {
    let handler = StubRoute::Handler(Arc::new(|request, answer| {
        let fresh = request
            .headers
            .iter()
            .any(|(_, value)| value == "Bearer fresh");
        answer.send(if fresh {
            reply(200, "{}")
        } else {
            refused(401, "UNAUTHENTICATED", "no")
        });
    }));
    let mut run = Run::with(vec![(format!("GET {}/ui-auth/a", root()), handler)]);
    run.says("auth-provider", "exists=true data={}");
    assert_eq!(run.requests(), 2);
}

#[test]
fn a_document_of_every_type_decodes() {
    let mut run = Run::with(vec![answers(
        lookup_url(),
        found(
            "ui-typed/x",
            json!({
                "a": { "timestampValue": "2026-01-01T00:00:00Z" },
                "b": { "bytesValue": "AQI=" },
                "c": { "geoPointValue": { "latitude": 1.5, "longitude": 2 } },
                "d": { "mapValue": { "fields": {
                    "__type__": { "stringValue": "__vector__" },
                    "value": { "arrayValue": { "values": [{ "doubleValue": 0.5 }] } },
                } } },
                "e": { "referenceValue": name_of("a/b") },
                "f": { "arrayValue": {} },
                "g": { "nullValue": "NULL_VALUE" },
            }),
        ),
    )]);
    run.says("typed", "timestamp bytes geo vector reference array null");
}

#[test]
fn a_type_the_client_does_not_know_is_invalid_data() {
    let mut run = Run::with(vec![answers(
        lookup_url(),
        found("ui-typed/x", json!({ "odd": { "colorValue": "red" } })),
    )]);
    run.says_like("bad-type", r"firestore\/invalid-data");
}

#[test]
fn a_snapshot_knows_its_document() {
    let mut run = Run::with(vec![answers(
        lookup_url(),
        found(
            "ui-cities/LA",
            json!({ "at": { "mapValue": { "fields": { "name": { "stringValue": "LA" } } } } }),
        ),
    )]);
    run.says(
        "snapshot",
        r#"LA true Some(String("LA")) true 6000 true ui-cities true true"#,
    );
    run.says_like("absent", r"firestore\/invalid-response");
}

#[test]
fn a_document_that_is_missing_has_no_data() {
    let mut run = Run::with(vec![answers(
        lookup_url(),
        json!([{ "missing": name_of("ui-cities/Atlantis"), "readTime": UPDATED }]),
    )]);
    run.says("absent", "false None");
}

#[test]
fn a_named_database_a_production_project_and_settings_choose_the_url() {
    let missing = |database: &str| json!([{ "missing": format!("projects/other-nsh/databases/{database}/documents/c/d") }]);
    let mut run = Run::with(vec![
        answers(
            "POST http://127.0.0.1:18081/v1/projects/other-nsh/databases/eu%20data/documents:batchGet",
            missing("eu data"),
        ),
        answers(
            "POST http://127.0.0.1:18082/v1/projects/other-nsh/databases/settings/documents:batchGet",
            missing("settings"),
        ),
    ]);
    run.says("named-database", "https://firestore.googleapis.com false");
    run.says("settings", "false");
}

#[test]
fn an_update_takes_field_paths_and_a_batch_is_one_commit() {
    let mut run = Run::with(vec![answers(commit_url(), json!({}))]);
    run.says("update", "ok");
    run.says("batch", "ok");
    let sent = run.sent(":commit");
    assert_eq!(
        sent[0],
        json!({ "writes": [{
            "update": {
                "name": name_of("ui-cities/LA"),
                "fields": { "at": { "mapValue": { "fields": { "name": { "stringValue": "x" } } } } },
            },
            "updateMask": { "fieldPaths": ["at.name"] },
            "updateTransforms": [{ "fieldPath": "seen", "setToServerValue": "REQUEST_TIME" }],
            "currentDocument": { "exists": true },
        }] })
    );
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["writes"].as_array().unwrap().len(), 3);
}

#[test]
fn limit_to_last_gives_the_documents_in_the_order_asked_for() {
    let mut run = Run::with(vec![answers(
        format!("POST {}:runQuery", root()),
        json!([
            { "document": { "name": name_of("ui-cities/B") } },
            { "document": { "name": name_of("ui-cities/A") } },
        ]),
    )]);
    run.says("last-cities", "A B 2 Some(1) true false");
}

#[test]
fn a_converter_makes_the_models_and_takes_them() {
    let mut run = Run::with(vec![
        answers(
            format!("POST {}:runQuery", root()),
            json!([{ "document": { "name": name_of("ui-cities/A"), "fields": {
                "name": { "stringValue": "Ay" }, "pop": { "integerValue": "1" }
            } } }]),
        ),
        answers(commit_url(), json!({})),
    ]);
    run.says("converted", r#"[City { name: "Ay", pop: 1 }] 20"#);
    assert_eq!(
        run.sent(":commit")[0]["writes"][0]["update"]["fields"],
        json!({ "name": { "stringValue": "New" }, "pop": { "integerValue": "7" } })
    );
}

#[test]
fn aggregates_keep_their_names() {
    let mut run = Run::with(vec![
        answers(
            format!("POST {}/ui-cities/LA:runAggregationQuery", root()),
            json!([{ "result": { "aggregateFields": {
                "a0": { "integerValue": "9" },
                "a1": { "nullValue": "NULL_VALUE" },
                "a2": { "integerValue": "2" },
            } } }]),
        ),
        answers(
            format!("POST {}:runAggregationQuery", root()),
            json!([{ "result": { "aggregateFields": { "a0": { "integerValue": "3" } } } }]),
        ),
    ]);
    run.says(
        "aggregate",
        r#"{"many": Integer(2), "mean": Null, "people": Integer(9)}"#,
    );
    run.says("count", "Some(3)");
    assert_eq!(
        run.sent("LA:runAggregationQuery")[0],
        json!({ "structuredAggregationQuery": {
            "structuredQuery": { "from": [{ "collectionId": "parts" }] },
            "aggregations": [
                { "alias": "a0", "sum": { "field": { "fieldPath": "pop" } } },
                { "alias": "a1", "avg": { "field": { "fieldPath": "pop" } } },
                { "alias": "a2", "count": {} },
            ],
        } })
    );
}

#[test]
fn a_commit_that_lost_the_race_runs_the_update_again() {
    let commits = AtomicU32::new(0);
    let handler = StubRoute::Handler(Arc::new(move |_, answer| {
        answer.send(match commits.fetch_add(1, Ordering::SeqCst) {
            0 => refused(409, "ABORTED", "no"),
            _ => reply(200, "{}"),
        });
    }));
    let la = found("ui-cities/LA", json!({ "pop": { "integerValue": "4" } }));
    let mut run = Run::with(vec![(commit_url(), handler), answers(lookup_url(), la)]);
    run.says("transaction", "4 after 2");
    let sent = run.sent(":commit");
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[0]["writes"][0]["currentDocument"],
        json!({ "updateTime": UPDATED })
    );
}

#[test]
fn a_code_that_cannot_be_retried_ends_the_transaction() {
    let la = found("ui-cities/LA", json!({ "pop": { "integerValue": "4" } }));
    let mut run = Run::with(vec![
        (commit_url(), refused(403, "PERMISSION_DENIED", "no").into()),
        answers(lookup_url(), la),
    ]);
    run.says("transaction", "firestore/permission-denied: no (403)");
    run.says("transaction-throws", "app/mine: mine");
    assert_eq!(run.sent(":commit").len(), 1);
}

#[test]
fn the_attempts_of_a_transaction_are_counted() {
    let mut run = Run::with(vec![(commit_url(), refused(409, "ABORTED", "no").into())]);
    run.says("transaction-once", "firestore/aborted: no (409)");
    assert_eq!(run.sent(":commit").len(), 1);
}

#[test]
fn the_timeout_ends_a_transaction_that_hangs() {
    let mut run = Run::with(Vec::new());
    run.says(
        "transaction-slow",
        "firestore/deadline-exceeded: the transaction took more than 2000 ms",
    );
}

#[test]
fn a_transaction_that_timed_out_does_not_run_again() {
    let mut run = Run::with(Vec::new());
    run.says("transaction-late", "firestore/deadline-exceeded 1");
}
