use std::time::Duration;

use nsh_core::{prelude::*, time::unix_ms};
use nsh_engine::{EngineConfig, Root, net::network};
use nsh_firebase_core::{FirebaseError, FirebaseOptions, initialize_app};
use nsh_firebase_firestore::{
    AggregateField, Bytes, CollectionReference, Direction, FieldPath, FieldValue, Fields, Filter,
    Firestore, GeoPoint, MockUserToken, Query, SetOptions, Timestamp, TransactionOptions, Value,
    VectorValue, WhereOp, fields, get_firestore,
};
use nsh_testing::Headless;
use serde_json::json;

const CASES: [&str; 12] = [
    "path",
    "types",
    "update",
    "update-missing",
    "add",
    "composite",
    "cursors",
    "group",
    "aggregate",
    "batch",
    "contended",
    "mock-user",
];

async fn ids(query: Query) -> Result<String, FirebaseError> {
    let snapshot = query.get().await?;
    let ids: Vec<&str> = snapshot.docs().iter().map(|doc| doc.id()).collect();
    Ok(ids.join(","))
}

fn integer(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Integer(value)) => *value,
        _ => -1,
    }
}

async fn seed(cities: &CollectionReference, run: &str) -> Result<(), FirebaseError> {
    let mut batch = cities.firestore().batch();
    for (id, state, pop, tags) in [
        ("LA", "CA", 400, vec!["sea", "sun"]),
        ("SF", "CA", 100, vec!["sea"]),
        ("NY", "NY", 800, vec!["sea", "cold"]),
        ("DC", "DC", 60, vec![]),
    ] {
        let data = fields! { "state" => state, "pop" => pop, "tags" => tags };
        batch.set(&cities.doc(id)?, &data)?;
    }
    for landmark in ["SF/sandbox-landmarks/GG", "LA/sandbox-landmarks/HW"] {
        batch.set(&cities.doc(landmark)?, &fields! { "run" => run })?;
    }
    batch.commit().await
}

async fn run(name: &str) -> Result<String, FirebaseError> {
    let app = initialize_app(FirebaseOptions::demo(), "sandbox-fs")?;
    let fs = Firestore::new(&app);
    let run = format!("rust-{name}-{}", unix_ms() as i64);
    let root = fs.doc(&format!("sandbox-fs/{run}"))?;
    let cities = root.collection("cities")?;
    let values = root.collection("values")?;
    match name {
        "path" => {
            let path = format!("{}/legacy/one", root.path());
            fs.set_doc(&path, &json!({ "n": 1 }), false).await?;
            let before = fs.get_doc(&path).await?;
            fs.delete_doc(&path).await?;
            let after = fs.get_doc(&path).await?;
            Ok(format!("{:?} {}", before.data, after.exists))
        }
        "types" => {
            let data = fields! {
                "nothing" => None::<bool>,
                "flag" => true,
                "whole" => i64::MAX,
                "real" => 1.5,
                "round" => 2.0,
                "huge" => f64::INFINITY,
                "when" => Timestamp::new(1_767_225_600, 123_456_000)?,
                "text" => "Zoë",
                "bytes" => Bytes::new([0, 1, 2, 255]),
                "reference" => root.clone(),
                "point" => GeoPoint::new(-12.25, 130.5)?,
                "list" => Value::Array(vec![1.into(), "two".into(), fields! { "three" => 3 }.into()]),
                "odd key" => fields! { "deep.key" => fields! { "on" => false } },
                "vector" => VectorValue::new([0.5, -1.25]),
            };
            let reference = values.doc("all")?;
            let mut stamped = data.clone();
            stamped.insert("at".to_owned(), FieldValue::ServerTimestamp.into());
            stamped.insert("nan".to_owned(), f64::NAN.into());
            reference.set(&stamped).await?;
            let mut read: Fields = reference.get().await?.data().cloned().unwrap_or_default();
            let nan = matches!(read.remove("nan"), Some(Value::Double(nan)) if nan.is_nan());
            let at = matches!(read.remove("at"), Some(Value::Timestamp(at)) if (at.to_millis() - unix_ms() as i64).abs() < 60_000);
            Ok(format!("{} {nan} {at}", read == data))
        }
        "update" => {
            let reference = values.doc("changed")?;
            let data = fields! {
                "n" => 1, "tags" => vec!["a", "b"], "gone" => 1,
                "map" => fields! { "keep" => 1, "change" => 1 },
            };
            reference.set(&data).await?;
            let changes = fields! {
                "n" => FieldValue::increment(4),
                "tags" => FieldValue::array_union(["c"]),
                "gone" => FieldValue::Delete,
                "map.change" => 2,
            };
            reference.update(&changes).await?;
            let tags = fields! { "tags" => FieldValue::array_remove(["a"]) };
            reference.update(&tags).await?;
            let merged = fields! { "map" => fields! { "merged" => 3 } };
            reference.set_with(&merged, &SetOptions::Merge).await?;
            let only = SetOptions::MergeFields(vec!["n".parse()?]);
            let last = fields! { "n" => 6, "ignored" => true };
            reference.set_with(&last, &only).await?;
            let wanted = fields! {
                "n" => 6, "tags" => vec!["b", "c"],
                "map" => fields! { "keep" => 1, "change" => 2, "merged" => 3 },
            };
            let read = reference.get().await?;
            Ok((read.data() == Some(&wanted)).to_string())
        }
        "update-missing" => {
            let missing = values.doc("nowhere")?;
            missing.update(&fields! { "n" => 1 }).await?;
            Ok("updated".to_owned())
        }
        "add" => {
            let added = values.add(&fields! { "n" => 1 }).await?;
            let before = added.get().await?.exists();
            added.delete().await?;
            Ok(format!("{before} {}", added.get().await?.exists()))
        }
        "composite" => {
            seed(&cities, &run).await?;
            let state = |id: &str| Filter::field("state", WhereOp::Equal, id);
            let small = Filter::field("pop", WhereOp::LessThan, 200)?;
            let found = [
                ids(cities.r#where("state", WhereOp::Equal, "CA")?.r#where(
                    "pop",
                    WhereOp::GreaterThan,
                    200,
                )?)
                .await?,
                ids(cities
                    .where_filter(Filter::or([
                        state("NY")?,
                        Filter::and([state("CA")?, small]),
                    ]))?
                    .order_by("pop", Direction::Asc)?)
                .await?,
                ids(cities
                    .r#where("state", WhereOp::In, vec!["NY", "DC"])?
                    .order_by("pop", Direction::Desc)?)
                .await?,
                ids(cities.r#where("tags", WhereOp::ArrayContains, "sun")?).await?,
                ids(cities
                    .r#where("tags", WhereOp::ArrayContainsAny, vec!["sun", "cold"])?
                    .order_by("pop", Direction::Asc)?)
                .await?,
                ids(cities.r#where(FieldPath::document_id(), WhereOp::GreaterThan, "LA")?).await?,
            ];
            Ok(found.join(" | "))
        }
        "cursors" => {
            seed(&cities, &run).await?;
            let by_pop = cities.order_by("pop", Direction::Asc)?;
            let first = by_pop.limit(2)?.get().await?;
            let second = &first.docs()[1];
            let found = [
                ids(by_pop.limit(2)?).await?,
                ids(by_pop.limit_to_last(2)?).await?,
                ids(by_pop.start_at([100.into()])?.end_at([400.into()])?).await?,
                ids(by_pop.start_after_document(second)?).await?,
                ids(by_pop.start_after_document(second)?.limit_to_last(1)?).await?,
            ];
            Ok(found.join(" | "))
        }
        "group" => {
            seed(&cities, &run).await?;
            let landmarks = fs.collection_group("sandbox-landmarks")?.r#where(
                "run",
                WhereOp::Equal,
                run.as_str(),
            )?;
            ids(landmarks).await
        }
        "aggregate" => {
            seed(&cities, &run).await?;
            let all = cities
                .aggregate([
                    ("all".to_owned(), AggregateField::Count),
                    ("people".to_owned(), AggregateField::sum("pop")?),
                    ("mean".to_owned(), AggregateField::average("pop")?),
                ])
                .get()
                .await?;
            let some = cities.r#where("state", WhereOp::Equal, "CA")?.count();
            Ok(format!("{:?} {:?}", all.data(), some.get().await?.count()))
        }
        "batch" => {
            let reference = values.doc("one")?;
            let one = fields! { "n" => 1 };
            let mut batch = fs.batch();
            batch
                .set(&reference, &one)?
                .update(&values.doc("missing")?, &one)?;
            let failed = match batch.commit().await {
                Ok(()) => "committed".to_owned(),
                Err(error) => error.code.to_string(),
            };
            let undone = reference.get().await?.exists();
            let mut batch = fs.batch();
            batch
                .set(&reference, &one)?
                .update(&reference, &fields! { "n" => FieldValue::increment(1) })?;
            batch.commit().await?;
            let n = integer(reference.get().await?.get("n")?);
            Ok(format!("{failed} {undone} {n}"))
        }
        "contended" => {
            let reference = values.doc("one")?;
            let watched = values.doc("watched")?;
            reference.set(&fields! { "n" => 1 }).await?;
            watched.set(&fields! { "n" => 1 }).await?;
            let mut attempts = 0;
            let result = fs
                .run_transaction(TransactionOptions::default(), async |transaction| {
                    attempts += 1;
                    let value = integer(transaction.get(&reference).await?.get("n")?)
                        + integer(transaction.get(&watched).await?.get("n")?);
                    if attempts == 1 {
                        watched.update(&fields! { "n" => 10 }).await?;
                    }
                    transaction.update(&reference, &fields! { "n" => value })?;
                    Ok(value)
                })
                .await?;
            let n = integer(reference.get().await?.get("n")?);
            Ok(format!("{result} {attempts} {n}"))
        }
        _ => {
            let amy = get_firestore(&initialize_app(FirebaseOptions::demo(), "rust-amy")?, None);
            let claims = MockUserToken::Claims(json!({ "sub": "rust-amy" }));
            amy.use_emulator("127.0.0.1", 18080, Some(claims))?;
            let own = amy.doc("private-fs/rust-amy")?;
            own.set(&fields! { "run" => run.as_str() }).await?;
            let read = own.get().await?.exists();
            let code = |error: FirebaseError| error.code.to_string();
            let other = amy.doc("private-fs/bob")?.get().await.map_err(code).err();
            let stranger = fs.doc("private-fs/bob")?.get().await.map_err(code).err();
            Ok(format!("{read} {other:?} {stranger:?}"))
        }
    }
}

#[component]
fn SandboxApp() -> impl IntoElement {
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

fn says(name: &str, line: &str) {
    let mut config = EngineConfig::new(Root::of::<SandboxApp>());
    config.network = Some(network());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("text:ready").unwrap();
    app.press(&format!("id:{name}")).unwrap();
    app.wait_for_within(&format!("text:/^{name}: /"), Duration::from_secs(20))
        .unwrap();
    app.wait_for(&format!("text:{name}: {line}")).unwrap();
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn documents_by_path() {
    says("path", r#"Some(Object {"n": Number(1)}) false"#);
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_document_of_every_value_type() {
    says("types", r#"true true true"#);
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn updates_field_values_and_merges() {
    says("update", r#"true"#);
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn an_added_document_can_be_deleted() {
    says("add", r#"true false"#);
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn composite_queries() {
    says("composite", r#"LA | SF,NY | NY,DC | LA | LA,NY | NY,SF"#);
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn cursors_and_limits() {
    says("cursors", r#"DC,SF | LA,NY | SF,LA | LA,NY | NY"#);
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_collection_group_query() {
    says("group", r#"HW,GG"#);
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn aggregates() {
    says(
        "aggregate",
        r#"{"all": Integer(4), "mean": Double(340.0), "people": Integer(1360)} Some(2)"#,
    );
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_batch_is_written_whole_or_not_at_all() {
    says("batch", r#"firestore/not-found false 2"#);
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_transaction_that_lost_to_another_write_runs_again() {
    says("contended", r#"11 2 11"#);
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_mock_user_reaches_what_is_its_own() {
    says(
        "mock-user",
        r#"true Some("firestore/permission-denied") Some("firestore/permission-denied")"#,
    );
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn an_update_of_a_missing_document_fails() {
    let mut config = EngineConfig::new(Root::of::<SandboxApp>());
    config.network = Some(network());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("text:ready").unwrap();
    app.press("id:update-missing").unwrap();
    app.wait_for(r"text:/^update-missing: firestore\/not-found/")
        .unwrap();
}
