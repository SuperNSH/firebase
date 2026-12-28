use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use nsh_core::{prelude::*, time::unix_ms};
use nsh_engine::{EngineConfig, Root, net::network};
use nsh_firebase_core::{FirebaseError, FirebaseOptions, delete_app, initialize_app};
use nsh_firebase_firestore::{
    DocumentChangeType, Firestore, QuerySnapshot, SnapshotListenOptions, Value, fields,
    get_firestore,
};
use nsh_testing::Headless;

const CASES: [&str; 4] = ["two-clients", "offline", "unsubscribe", "restart"];

type Seen = Rc<RefCell<Vec<String>>>;

fn client(name: &str) -> Result<Firestore, FirebaseError> {
    Ok(get_firestore(
        &initialize_app(FirebaseOptions::demo(), name)?,
        None,
    ))
}

async fn until(check: impl Fn() -> bool) -> Result<(), FirebaseError> {
    for _ in 0..300 {
        if check() {
            return Ok(());
        }
        timer(Duration::from_millis(50)).await;
    }
    Err(FirebaseError::new(
        "test/silent",
        "the listener never heard it",
    ))
}

fn detached(work: impl Future<Output = ()> + 'static) {
    Owner::detached().run(|| spawn(work));
}

fn kind(change_type: DocumentChangeType) -> &'static str {
    match change_type {
        DocumentChangeType::Added => "added",
        DocumentChangeType::Removed => "removed",
        DocumentChangeType::Modified => "modified",
    }
}

fn record(seen: &Seen) -> impl Fn(Result<QuerySnapshot, FirebaseError>) + 'static {
    let seen = Rc::clone(seen);
    move |snapshot| match snapshot {
        Ok(snapshot) => {
            let mut seen = seen.borrow_mut();
            seen.push("snapshot".to_owned());
            for change in snapshot.doc_changes() {
                seen.push(format!("{}:{}", kind(change.change_type), change.doc.id()));
            }
        }
        Err(error) => seen.borrow_mut().push(error.code),
    }
}

fn has(seen: &Seen, entry: &str) -> bool {
    seen.borrow().iter().any(|known| known == entry)
}

fn changes_of(seen: &Seen, id: &str) -> String {
    let suffix = format!(":{id}");
    let kinds: Vec<String> = seen
        .borrow()
        .iter()
        .filter_map(|entry| entry.strip_suffix(&suffix).map(str::to_owned))
        .collect();
    kinds.join(",")
}

async fn two_clients(run: &str) -> Result<String, FirebaseError> {
    let (a, b) = (client("live-a")?, client("live-b")?);
    let place = format!("sandbox-live/{run}/two");
    let (seen_a, seen_b) = (Seen::default(), Seen::default());
    let options = SnapshotListenOptions::default();
    let _a = a
        .collection(&place)?
        .on_snapshot(options, record(&seen_a))?;
    let _b = b
        .collection(&place)?
        .on_snapshot(options, record(&seen_b))?;
    until(|| has(&seen_a, "snapshot") && has(&seen_b, "snapshot")).await?;
    let x = a.doc(&format!("{place}/x"))?;
    x.set(&fields! { "n" => 1 }).await?;
    until(|| has(&seen_b, "added:x")).await?;
    x.update(&fields! { "n" => 2 }).await?;
    until(|| has(&seen_b, "modified:x")).await?;
    let y = b.doc(&format!("{place}/y"))?;
    y.set(&fields! { "n" => 1 }).await?;
    until(|| has(&seen_a, "added:y")).await?;
    x.delete().await?;
    until(|| has(&seen_b, "removed:x")).await?;
    Ok(format!(
        "x:{} y:{}",
        changes_of(&seen_b, "x"),
        changes_of(&seen_a, "y")
    ))
}

async fn offline(run: &str) -> Result<String, FirebaseError> {
    let c = client("live-c")?;
    let target = c.doc(&format!("sandbox-live/{run}/offline/one"))?;
    let metas = Seen::default();
    let shown = Rc::clone(&metas);
    let options = SnapshotListenOptions {
        include_metadata_changes: true,
    };
    let listening = target.on_snapshot(options, move |snapshot| {
        let Ok(snapshot) = snapshot else {
            return;
        };
        let value = match snapshot.get("n") {
            Ok(Some(Value::Integer(n))) => n.to_string(),
            _ => "none".to_owned(),
        };
        let metadata = snapshot.metadata();
        let pending = if metadata.has_pending_writes {
            "p"
        } else {
            "s"
        };
        let cached = if metadata.from_cache { "c" } else { "n" };
        shown
            .borrow_mut()
            .push(format!("{value}/{pending}/{cached}"));
    })?;
    until(|| !metas.borrow().is_empty()).await?;
    c.disable_network()?;
    let written = Rc::new(Cell::new(None));
    let (writer, done) = (target.clone(), Rc::clone(&written));
    detached(async move {
        let result = writer.set(&fields! { "n" => 1 }).await;
        done.set(Some(result.is_ok()));
    });
    until(|| has(&metas, "1/p/c")).await?;
    let settled = Rc::new(Cell::new(false));
    let (waiting, finished) = (c.clone(), Rc::clone(&settled));
    detached(async move {
        let _ = waiting.wait_for_pending_writes().await;
        finished.set(true);
    });
    timer(Duration::from_millis(300)).await;
    let waited_offline = settled.get();
    c.enable_network()?;
    until(|| written.get().is_some() && settled.get()).await?;
    until(|| has(&metas, "1/s/n")).await?;
    drop(listening);
    let server = match target.get().await?.get("n")? {
        Some(Value::Integer(n)) => *n,
        _ => -1,
    };
    let last = metas.borrow().last().cloned().unwrap_or_default();
    Ok(format!(
        "{waited_offline} {} {last} {server}",
        has(&metas, "1/p/c")
    ))
}

async fn unsubscribe(run: &str) -> Result<String, FirebaseError> {
    let d = client("live-d")?;
    let place = d.collection(&format!("sandbox-live/{run}/quiet"))?;
    let calls = Rc::new(Cell::new(0));
    let counted = Rc::clone(&calls);
    let listening = place.on_snapshot(SnapshotListenOptions::default(), move |_| {
        counted.set(counted.get() + 1);
    })?;
    until(|| calls.get() > 0).await?;
    let during = d.listen_stats();
    drop(listening);
    place.doc("z")?.set(&fields! { "n" => 1 }).await?;
    timer(Duration::from_millis(1_500)).await;
    let after = d.listen_stats();
    Ok(format!(
        "{} {}/{} {}/{}/{}/{}/{}",
        calls.get(),
        during.listeners,
        during.connected,
        after.listeners,
        after.targets,
        after.documents,
        after.pending_writes,
        after.connected
    ))
}

async fn restart(run: &str) -> Result<String, FirebaseError> {
    let path = format!("sandbox-live/{run}/restart/one");
    let app = initialize_app(FirebaseOptions::demo(), "live-e")?;
    let first = get_firestore(&app, None);
    first.disable_network()?;
    let target = first.doc(&path)?;
    detached(async move {
        let _ = target.set(&fields! { "n" => 7 }).await;
    });
    timer(Duration::from_millis(1_000)).await;
    first.terminate();
    delete_app(&app);
    let second = client("live-e")?;
    second.doc(&path)?.get().await?;
    let other = client("live-f")?.doc(&path)?;
    for _ in 0..200 {
        if let Some(Value::Integer(n)) = other.get().await?.get("n")? {
            return Ok(n.to_string());
        }
        timer(Duration::from_millis(50)).await;
    }
    Ok("lost".to_owned())
}

async fn run(name: &str) -> Result<String, FirebaseError> {
    let run = format!("rust-{name}-{}", unix_ms() as i64);
    match name {
        "two-clients" => two_clients(&run).await,
        "offline" => offline(&run).await,
        "restart" => restart(&run).await,
        _ => unsubscribe(&run).await,
    }
}

#[component]
fn LiveApp() -> impl IntoElement {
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
    let mut config = EngineConfig::new(Root::of::<LiveApp>());
    config.network = Some(network());
    let mut app = Headless::start(config).unwrap();
    app.wait_for("text:ready").unwrap();
    app.press(&format!("id:{name}")).unwrap();
    app.wait_for_within(&format!("text:/^{name}: /"), Duration::from_secs(30))
        .unwrap();
    app.wait_for(&format!("text:{name}: {line}")).unwrap();
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn two_clients_see_each_others_writes() {
    says("two-clients", "x:added,modified,removed y:added");
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn an_offline_write_shows_at_once_and_reaches_the_server_on_reconnect() {
    says("offline", "false true 1/s/n 1");
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_write_made_offline_survives_a_restart_and_reaches_the_server() {
    says("restart", "7");
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn an_unsubscribed_listener_hears_nothing_and_leaves_nothing_behind() {
    says("unsubscribe", "1 1/true 0/0/0/0/false");
}
