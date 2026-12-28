use std::{
    cell::Cell,
    fs,
    io::{Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    rc::Rc,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use nsh_firebase_core::{FirebaseError, FirebaseOptions, initialize_app};
use nsh_firebase_storage::{
    FirebaseStorage, ListOptions, SettableMetadata, StorageRef, TaskState, UploadState,
};
use nsh_testing::{Headless, UreqNetwork};

const PATH: &str = "sandbox/storage-crate/fixture.txt";
const FIXTURE: &[u8] =
    b"nsh-firebase storage sandbox fixture: the bytes a real emulator round-trips.";

fn progress_log() -> &'static Mutex<Vec<String>> {
    static LOG: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    LOG.get_or_init(|| Mutex::new(Vec::new()))
}

#[component]
fn SandboxApp() -> impl IntoElement {
    let line = signal(String::from("sandbox running"));
    let line_for_run = line;
    view()
        .flex_1()
        .gap_1()
        .child(text(move || line.get()))
        .child(
            view()
                .test_id("go")
                .on_press(move || {
                    let line = line_for_run;
                    let app = initialize_app(FirebaseOptions::demo(), "storage-sandbox").unwrap();
                    let storage = FirebaseStorage::new(&app).unwrap();
                    spawn(async move {
                        match round_trip(&storage).await {
                            Ok(summary) => line.set(summary),
                            Err(error) => line.set(format!("sandbox err {error}")),
                        }
                    });
                })
                .child(text("go")),
        )
}

async fn round_trip(storage: &FirebaseStorage) -> Result<String, FirebaseError> {
    let reference = storage.r#ref(PATH);
    let task = {
        let metadata = SettableMetadata {
            content_type: Some("text/plain".to_owned()),
            ..SettableMetadata::default()
        };
        reference.upload(FIXTURE.to_vec(), Some(metadata))
    };
    loop {
        let snapshot = task.progress().get();
        progress_log().lock().unwrap().push(format!(
            "{}/{} {}",
            snapshot.bytes_transferred,
            snapshot.total_bytes,
            snapshot.state.as_str()
        ));
        if snapshot.state == UploadState::Done || snapshot.state == UploadState::Error {
            break;
        }
        timer(Duration::from_millis(16)).await;
    }
    let uploaded = task.finished().await?;
    let url = reference.download_url().await?;
    let bytes = reference.download().await?;
    if bytes != FIXTURE {
        return Err(FirebaseError::new(
            "storage/unknown",
            "the downloaded bytes differ from the fixture",
        ));
    }
    let listed = storage
        .r#ref("sandbox/storage-crate")
        .list(Some(10), None)
        .await?;
    let was_listed = listed.items.iter().any(|item| item == PATH);
    reference.delete().await?;
    let gone = reference.download().await;
    Ok(format!(
        "sandbox ok size={} url-token={} listed={} deleted-gone={}",
        uploaded.size.unwrap_or(0),
        url.contains("token="),
        was_listed,
        gone.err().map(|error| error.code).unwrap_or_default(),
    ))
}

#[test]
#[ignore = "sandbox: needs emulator suite"]
fn upload_download_url_round_trip_and_delete() {
    progress_log().lock().unwrap().clear();
    let mut config = EngineConfig::new(Root::of::<SandboxApp>());
    config.network = Some(Arc::new(UreqNetwork::new()));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("text:sandbox running").unwrap();
    app.press("id:go").unwrap();
    app.wait_until("the round trip ends", Duration::from_secs(30), |screen| {
        screen
            .texts()
            .iter()
            .any(|text| text.starts_with("sandbox ok") || text.starts_with("sandbox err"))
    })
    .unwrap();

    let summary = app
        .screen()
        .texts()
        .into_iter()
        .find(|text| text.starts_with("sandbox ok") || text.starts_with("sandbox err"))
        .unwrap()
        .to_owned();
    assert!(
        summary.starts_with("sandbox ok"),
        "the round trip failed: {summary}"
    );
    assert!(summary.contains("url-token=true"), "{summary}");
    assert!(summary.contains("listed=true"), "{summary}");
    assert!(
        summary.contains("deleted-gone=storage/object-not-found"),
        "{summary}"
    );
    let progress = progress_log().lock().unwrap();
    assert!(
        progress.iter().any(|entry| entry.ends_with(" running")),
        "progress events were expected, got {progress:?}"
    );
    assert!(
        progress.contains(&format!("{}/{} done", FIXTURE.len(), FIXTURE.len())),
        "the last progress event names every byte, got {progress:?}"
    );
}

const SLICE: u64 = 256 * 1024;

fn run(root: Root) -> String {
    let mut config = EngineConfig::new(root);
    config.network = Some(Arc::new(UreqNetwork::new()));
    let mut app = Headless::start(config).unwrap();
    app.wait_until("a result", Duration::from_secs(60), |screen| {
        screen
            .texts()
            .iter()
            .any(|text| text.starts_with("result "))
    })
    .unwrap();
    let texts = app.screen().texts();
    texts
        .iter()
        .find_map(|text| text.strip_prefix("result "))
        .unwrap()
        .to_owned()
}

macro_rules! live {
    ($work:expr) => {{
        #[component]
        fn LiveApp() -> impl IntoElement {
            let line = signal(String::from("running"));
            spawn(async move {
                let answer: Result<String, FirebaseError> = $work.await;
                let answer = answer.unwrap_or_else(|error| error.to_string());
                line.set(format!("result {answer}"));
            });
            view().flex_1().child(text(move || line.get()))
        }
        run(Root::of::<LiveApp>())
    }};
}

fn object(path: &str) -> StorageRef {
    let app = initialize_app(FirebaseOptions::demo(), "storage-live").unwrap();
    FirebaseStorage::new(&app).unwrap().r#ref(path)
}

fn pattern(length: usize) -> Vec<u8> {
    (0..length).map(|index| (index % 251) as u8).collect()
}

async fn paused_twice() -> Result<String, FirebaseError> {
    let reference = object("sandbox/storage-crate/paused.bin");
    let task = reference.upload(pattern(1_000_000), None);
    let pauses = Rc::new(Cell::new(0));
    let (control, count) = (task.clone(), Rc::clone(&pauses));
    let _listening = task.on_state_changed(move |snapshot| {
        let reached = snapshot.bytes_transferred >= SLICE * (count.get() + 1);
        if snapshot.state != TaskState::Running || !reached || count.get() == 2 {
            return;
        }
        count.set(count.get() + 1);
        control.pause();
        let control = control.clone();
        spawn(async move {
            timer(Duration::from_millis(200)).await;
            control.resume();
        });
    });
    task.finished().await?;
    let same = reference.download().await? == pattern(1_000_000);
    reference.delete().await?;
    Ok(format!("{} {same}", pauses.get()))
}

#[test]
#[ignore = "sandbox: needs emulator suite"]
fn an_upload_paused_and_resumed_twice_arrives_whole() {
    assert_eq!(live!(paused_twice()), "2 true");
}

async fn canceled_late() -> Result<String, FirebaseError> {
    let reference = object("sandbox/storage-crate/canceled.bin");
    let task = reference.upload(pattern(700_000), None);
    let control = task.clone();
    let _listening = task.on_state_changed(move |snapshot| {
        if snapshot.bytes_transferred == SLICE {
            control.cancel();
        }
    });
    let outcome = task.finished().await.unwrap_err().code;
    timer(Duration::from_millis(500)).await;
    let state = task.task_snapshot().state.as_str();
    let gone = reference.get_metadata().await.unwrap_err().code;
    Ok(format!("{outcome} {state} {gone}"))
}

#[test]
#[ignore = "sandbox: needs emulator suite"]
fn an_upload_canceled_with_one_slice_left_leaves_no_object() {
    assert_eq!(
        live!(canceled_late()),
        "storage/canceled canceled storage/object-not-found"
    );
}

async fn files() -> Result<String, FirebaseError> {
    let folder = std::env::temp_dir().join(format!("nsh-storage-live-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let (up, down) = (folder.join("up.png"), folder.join("down.png"));
    fs::write(&up, pattern(700_000)).unwrap();
    let reference = object("sandbox/storage-crate/file.png");
    let uploaded = reference
        .put_file(up.to_str().unwrap(), None)
        .finished()
        .await?;
    reference
        .write_to_file(down.to_str().unwrap())
        .finished()
        .await?;
    let same = fs::read(&down).unwrap() == pattern(700_000);
    fs::remove_dir_all(&folder).unwrap();
    reference.delete().await?;
    Ok(format!("{:?} {same}", uploaded.content_type))
}

#[test]
#[ignore = "sandbox: needs emulator suite"]
fn a_file_goes_up_and_comes_down() {
    assert_eq!(live!(files()), "Some(\"image/png\") true");
}

async fn listed() -> Result<String, FirebaseError> {
    let folder = object("sandbox/storage-crate-list");
    let names = ["a.txt", "b.txt", "c.txt", "inner/d.txt"];
    for name in names {
        let task = folder.child(name).upload(name.as_bytes().to_vec(), None);
        task.finished().await?;
    }
    let mut options = ListOptions {
        max_results: Some(2),
        page_token: None,
    };
    let first = folder.list_page(options.clone()).await?;
    options.page_token.clone_from(&first.next_page_token);
    let second = folder.list_page(options).await?;
    let all = folder.list_all().await?;
    for name in names {
        folder.child(name).delete().await?;
    }
    let items: Vec<_> = all.items.iter().map(StorageRef::name).collect();
    let prefixes: Vec<_> = all.prefixes.iter().map(StorageRef::name).collect();
    Ok(format!(
        "{} {} {} {items:?} {prefixes:?}",
        first.items.len(),
        first.next_page_token.is_some(),
        second.items.len() + second.prefixes.len() > 0,
    ))
}

#[test]
#[ignore = "sandbox: needs emulator suite"]
fn list_pages_follow_their_token() {
    assert_eq!(
        live!(listed()),
        r#"2 true true ["a.txt", "b.txt", "c.txt"] ["inner"]"#
    );
}

static REFUSED: AtomicUsize = AtomicUsize::new(0);

const REFUSALS: usize = 2;

fn read_request(client: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    let head = loop {
        let read = client.read(&mut buffer).ok().filter(|read| *read > 0)?;
        bytes.extend(&buffer[..read]);
        if let Some(end) = bytes.windows(4).position(|four| four == b"\r\n\r\n") {
            break end + 4;
        }
    };
    let mut body = bytes.split_off(head);
    let head = String::from_utf8(bytes).ok()?;
    let length = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        })
        .unwrap_or(0);
    while body.len() < length {
        let read = client.read(&mut buffer).ok().filter(|read| *read > 0)?;
        body.extend(&buffer[..read]);
    }
    Some((head, body))
}

fn serve_once(mut client: TcpStream) -> Option<()> {
    let (head, body) = read_request(&mut client)?;
    let is_slice = head
        .to_lowercase()
        .contains("x-goog-upload-command: upload");
    if is_slice && REFUSED.fetch_add(1, Ordering::SeqCst) < REFUSALS {
        let refusal = "HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        client.write_all(refusal.as_bytes()).ok()?;
        return client.shutdown(Shutdown::Write).ok();
    }
    let (line, headers) = head.split_once("\r\n")?;
    let headers: Vec<_> = headers
        .lines()
        .filter(|header| !header.is_empty())
        .filter(|header| !header.to_lowercase().starts_with("connection:"))
        .collect();
    let mut server = TcpStream::connect("127.0.0.1:19199").ok()?;
    let request = format!(
        "{line}\r\n{}\r\nConnection: close\r\n\r\n",
        headers.join("\r\n")
    );
    server.write_all(request.as_bytes()).ok()?;
    server.write_all(&body).ok()?;
    std::io::copy(&mut server, &mut client).ok()?;
    client.shutdown(Shutdown::Write).ok()
}

fn failing_emulator() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::Builder::new()
        .name("failing-emulator".to_owned())
        .spawn(move || {
            for client in listener.incoming().flatten() {
                thread::Builder::new()
                    .name("failing-emulator-client".to_owned())
                    .spawn(move || serve_once(client))
                    .expect("a thread serves the client");
            }
        })
        .expect("a thread accepts the clients");
    port
}

async fn retried() -> Result<String, FirebaseError> {
    let app = initialize_app(FirebaseOptions::demo(), "storage-retried")?;
    let storage = FirebaseStorage::new(&app)?;
    storage.connect_emulator("127.0.0.1", failing_emulator());
    let reference = storage.r#ref("sandbox/storage-crate/retried.bin");
    let uploaded = reference.upload(pattern(600_000), None).finished().await?;
    let same = reference.download().await? == pattern(600_000);
    reference.delete().await?;
    let refused = REFUSED.load(Ordering::SeqCst).min(REFUSALS);
    Ok(format!("{:?} {same} {refused}", uploaded.size))
}

#[test]
#[ignore = "sandbox: needs emulator suite"]
fn an_upload_goes_on_after_forced_503s() {
    assert_eq!(live!(retried()), "Some(600000) true 2");
}
