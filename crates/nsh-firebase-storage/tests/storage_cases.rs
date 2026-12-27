mod support;

use std::{
    cell::{Cell, RefCell},
    fs,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, SystemTime},
};

use nsh_core::{element::create_root, prelude::*};
use nsh_engine::{Clock, EngineConfig, Root};
use nsh_firebase_core::{
    FirebaseError, FirebaseHost, FirebaseOptions, host::HostCallFuture, initialize_app,
    set_default_host, wire::Capabilities,
};
use nsh_firebase_storage::{
    FirebaseStorage, ListOptions, MetadataField, ObjectMetadata, SettableMetadata, StorageRef,
    StringFormat, TaskState, UploadTask,
};
use nsh_testing::{Headless, StubNetwork};
use serde_json::json;

use crate::support::{BUCKET, OLD_SESSION, Seen, Server, Session, late, lost, reply, status};

const SLICE: u64 = 256 * 1024;

fn run(root: Root, server: &Arc<Server>) -> String {
    let clock = Clock::manual(SystemTime::UNIX_EPOCH + Duration::from_secs(1_767_258_000));
    let network = StubNetwork::new(server.routes()).with_clock(clock.clone());
    let mut config = EngineConfig::new(root);
    config.clock = clock;
    config.network = Some(Arc::new(network));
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

macro_rules! case {
    ($server:expr, $work:expr) => {{
        #[component]
        fn CaseApp() -> impl IntoElement {
            let line = signal(String::from("running"));
            spawn(async move {
                let answer: String = $work.await;
                line.set(format!("result {answer}"));
            });
            view().flex_1().child(text(move || line.get()))
        }
        run(Root::of::<CaseApp>(), $server)
    }};
}

fn storage() -> FirebaseStorage {
    let app = initialize_app(FirebaseOptions::demo(), "storage-cases").unwrap();
    FirebaseStorage::new(&app).unwrap()
}

fn object(path: &str) -> StorageRef {
    storage().r#ref(path)
}

fn code<T>(result: Result<T, FirebaseError>) -> String {
    result.map_or_else(|error| error.code, |_| "none".to_owned())
}

async fn code_of(task: UploadTask) -> String {
    code(task.finished().await)
}

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("nsh-storage-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    folder.join(name)
}

fn path(name: &str) -> String {
    scratch(name).to_str().unwrap().to_owned()
}

fn with_file(body: &[u8]) -> Arc<Server> {
    let server = Server::new();
    server.put("st/file.txt", body, json!({}));
    server
}

fn starts(server: &Server) -> Vec<Seen> {
    let seen = server.seen();
    seen.into_iter()
        .filter(|seen| seen.command() == "start")
        .collect()
}

async fn pause_twice() -> String {
    let task = object("st/big.bin").upload(vec![65; 1_000_000], None);
    let pauses = Rc::new(Cell::new(0));
    let states = Rc::new(RefCell::new(Vec::new()));
    let (control, count, heard) = (task.clone(), Rc::clone(&pauses), Rc::clone(&states));
    let _listening = task.on_state_changed(move |snapshot| {
        let state = snapshot.state.as_str();
        if heard.borrow().last() != Some(&state) {
            heard.borrow_mut().push(state);
        }
        let reached = snapshot.bytes_transferred >= SLICE * (count.get() + 1);
        if snapshot.state != TaskState::Running || !reached || count.get() == 2 {
            return;
        }
        count.set(count.get() + 1);
        control.pause();
        let control = control.clone();
        spawn(async move {
            timer(Duration::from_millis(100)).await;
            control.resume();
        });
    });
    let outcome = code(task.finished().await);
    let has_session = task.session_url().is_some();
    let states = states.borrow().join(" ");
    format!("{outcome} {has_session} {states}")
}

#[test]
fn pause_and_resume_twice_go_on_from_the_same_session() {
    let server = Server::new();
    assert_eq!(
        case!(&server, pause_twice()),
        "none true running paused running paused running success"
    );
    assert_eq!(starts(&server).len(), 1);
    assert_eq!(server.object("st/big.bin").len(), 1_000_000);
}

async fn resume_at_once() -> String {
    let task = object("st/big.bin").upload(vec![65; 300_000], None);
    let early = [task.resume(), task.pause(), task.pause(), task.resume()];
    let outcome = code(task.finished().await);
    let after = [task.pause(), task.resume(), task.cancel()];
    format!("{outcome} {early:?} {after:?}")
}

#[test]
fn a_pause_resumed_at_once_ends_and_a_finished_task_takes_no_command() {
    assert_eq!(
        case!(&Server::new(), resume_at_once()),
        "none [false, true, false, true] [false, false, false]"
    );
}

async fn cancel_last_slice() -> String {
    let task = object("st/big.bin").upload(vec![65; 600_000], None);
    while task.task_snapshot().bytes_transferred < SLICE {
        timer(Duration::from_millis(16)).await;
    }
    timer(Duration::from_millis(16)).await;
    let canceled = task.cancel();
    let outcome = code(task.finished().await);
    timer(Duration::from_secs(5)).await;
    let state = task.task_snapshot().state.as_str();
    format!("{canceled} {outcome} {state} {}", task.cancel())
}

#[test]
fn a_cancel_in_the_last_slice_ends_canceled_and_tells_the_server() {
    let server = Server::new();
    server.once(Seen::is_final_slice, || {
        late(reply(200, &[("X-Goog-Upload-Status", "final")], "{}"))
    });
    assert_eq!(
        case!(&server, cancel_last_slice()),
        "true storage/canceled canceled false"
    );
    assert_eq!(
        server.commands(),
        ["start", "query", "upload", "upload, finalize", "cancel"]
    );
}

async fn cancel_paused() -> String {
    let task = object("st/big.bin").upload(vec![65; 600_000], None);
    task.pause();
    let canceled = task.cancel();
    format!(
        "{canceled} {} {}",
        code(task.finished().await),
        task.resume()
    )
}

#[test]
fn a_paused_task_can_be_canceled() {
    assert_eq!(
        case!(&Server::new(), cancel_paused()),
        "true storage/canceled false"
    );
}

async fn observed() -> String {
    let metadata = SettableMetadata {
        content_type: Some("text/plain".to_owned()),
        ..SettableMetadata::default()
    };
    let task = object("st/small.txt").upload(vec![65; 10], Some(metadata));
    let before = task.task_snapshot();
    let heard = Rc::new(RefCell::new(Vec::new()));
    let kept = Rc::clone(&heard);
    let _listening = task.on_state_changed(move |snapshot| {
        kept.borrow_mut().push(snapshot.state.as_str());
    });
    let dropped = Rc::clone(&heard);
    drop(task.on_state_changed(move |_| dropped.borrow_mut().push("stopped")));
    let outcome = code(task.finished().await);
    let heard = heard.borrow().join(" ");
    format!(
        "{} {:?} {} {outcome} {heard}",
        before.state.as_str(),
        before.metadata.content_type,
        before.r#ref,
    )
}

#[test]
fn observers_hear_the_task() {
    assert_eq!(
        case!(&Server::new(), observed()),
        format!("running Some(\"text/plain\") gs://{BUCKET}/st/small.txt none running success")
    );
}

async fn upload() -> String {
    code_of(object("st/a.txt").upload(vec![65; 300_000], None)).await
}

#[test]
fn an_upload_goes_on_after_a_503_a_429_a_408_and_a_lost_connection() {
    let server = Server::new();
    server.once(|seen| seen.command() == "start", || status(503));
    server.once(|seen| seen.command() == "query", || status(429));
    server.once(Seen::is_slice, || status(408));
    server.once(Seen::is_final_slice, lost);
    assert_eq!(case!(&server, upload()), "none");
    assert_eq!(server.object("st/a.txt").len(), 300_000);
    assert_eq!(starts(&server).len(), 2);
}

async fn limited() -> String {
    let storage = storage();
    storage.set_max_upload_retry_time(Duration::from_secs(3));
    let task = storage.r#ref("st/a.txt").upload(vec![65; 10], None);
    let failed = task.finished().await.unwrap_err();
    let limit = storage.max_upload_retry_time().as_millis();
    format!("{limit} {} {:?}", failed.code, failed.native_code)
}

#[test]
fn an_upload_that_keeps_failing_ends_at_its_retry_time() {
    let server = Server::new();
    server.always(Seen::is_slice, || status(503));
    assert_eq!(
        case!(&server, limited()),
        "3000 storage/retry-limit-exceeded Some(\"storage/unknown\")"
    );
    let seen = server.seen();
    assert!(seen.iter().filter(|seen| seen.is_slice()).count() > 1);
}

#[test]
fn a_refusal_is_not_retried() {
    let server = Server::new();
    server.always(Seen::is_slice, || status(403));
    assert_eq!(case!(&server, upload()), "storage/unauthorized");
    assert_eq!(server.commands(), ["start", "query", "upload"]);
}

async fn resume_session() -> String {
    code_of(object("st/big.bin").resume_upload(vec![65; 600_000], OLD_SESSION)).await
}

fn old_session(size: usize, is_final: bool) -> Arc<Server> {
    let server = Server::new();
    server.put("st/big.bin", vec![65; 600_000], json!({}));
    server.open_session(
        OLD_SESSION,
        Session {
            name: "st/big.bin".to_owned(),
            body: vec![65; size],
            is_final,
        },
    );
    server
}

#[test]
fn an_upload_whose_last_answer_was_lost_is_confirmed_from_its_metadata() {
    let server = old_session(600_000, true);
    assert_eq!(case!(&server, resume_session()), "none");
    assert_eq!(server.commands(), ["query"]);
}

#[test]
fn a_session_of_another_size_is_refused() {
    let server = old_session(600_001, false);
    assert_eq!(
        case!(&server, resume_session()),
        "storage/server-file-wrong-size"
    );
}

async fn checksum() -> String {
    let metadata = SettableMetadata {
        md5_hash: Some("AAAAAAAAAAAAAAAAAAAAAA==".to_owned()),
        ..SettableMetadata::default()
    };
    code_of(object("st/sum.txt").upload(vec![65; 10], Some(metadata))).await
}

#[test]
fn an_object_with_another_checksum_is_refused() {
    let server = Server::new();
    server.once(Seen::is_final_slice, || {
        let body = r#"{"name":"st/sum.txt","md5Hash":"BBBBBBBBBBBBBBBBBBBBBB=="}"#;
        reply(200, &[("X-Goog-Upload-Status", "final")], body)
    });
    assert_eq!(case!(&server, checksum()), "storage/invalid-checksum");
}

async fn empty() -> String {
    let reference = object("st/empty");
    let uploaded = code_of(reference.upload(Vec::new(), None)).await;
    let bytes = reference.get_bytes(Some(10)).await.unwrap();
    let streamed = reference.get_stream(None).next().await.is_none();
    format!("{uploaded} {} {streamed}", bytes.len())
}

#[test]
fn an_empty_object_uploads_and_downloads() {
    assert_eq!(case!(&Server::new(), empty()), "none 0 true");
}

async fn orphan() -> String {
    let (owner, task) = create_root(|| object("st/a.txt").upload(vec![65; 300_000], None));
    owner.dispose();
    code(task.finished().await)
}

#[test]
fn an_upload_outlives_the_view_that_started_it() {
    assert_eq!(case!(&Server::new(), orphan()), "none");
}

async fn strings() -> String {
    let text = "data:text/css;base64,aGk=";
    let task = object("st/a.css").put_string(text, StringFormat::DataUrl, None);
    let uploaded = code_of(task.unwrap()).await;
    let refused = object("st/b").put_string("a", StringFormat::Base64, None);
    format!("{uploaded} {}", code(refused))
}

#[test]
fn strings_upload_by_their_format() {
    let server = Server::new();
    assert_eq!(case!(&server, strings()), "none storage/invalid-argument");
    assert_eq!(server.object("st/a.css"), b"hi");
    let starts = starts(&server);
    assert_eq!(
        starts[0].header("X-Goog-Upload-Header-Content-Type"),
        Some("text/css")
    );
}

async fn streamed(limit: Option<u64>) -> String {
    let mut stream = object("st/file.txt").get_stream(limit);
    let mut bytes = Vec::new();
    while let Some(part) = stream.next().await {
        bytes.extend(part.unwrap());
    }
    String::from_utf8(bytes).unwrap()
}

async fn reads() -> String {
    let mut read = Vec::new();
    for limit in [None, Some(4), Some(0)] {
        let bytes = object("st/file.txt").get_bytes(limit).await.unwrap();
        read.push(String::from_utf8(bytes).unwrap());
    }
    read.push(streamed(None).await);
    read.push(streamed(Some(3)).await);
    let mut missing = object("st/none.txt").get_stream(None);
    let failed = missing.next().await.unwrap();
    read.push(code(failed));
    read.push(missing.next().await.is_none().to_string());
    read.join(",")
}

#[test]
fn bytes_and_streams_stop_at_their_largest_size() {
    let server = with_file(b"file-bytes");
    assert_eq!(
        case!(&server, reads()),
        "file-bytes,file,,file-bytes,fil,storage/object-not-found,true"
    );
    let ranges: Vec<_> = server
        .seen()
        .iter()
        .filter(|seen| seen.url.contains("alt=media"))
        .map(|seen| seen.header("Range").unwrap_or("whole").to_owned())
        .collect();
    assert_eq!(
        ranges,
        ["whole", "bytes=0-3", "bytes=0-0", "bytes=0-9", "bytes=0-2"]
    );
}

async fn lists() -> String {
    let folder = object("st");
    let options = ListOptions {
        max_results: Some(1),
        page_token: None,
    };
    let page = folder.list_page(options).await.unwrap();
    let all = folder.list_all().await.unwrap();
    let names = |refs: &[StorageRef]| {
        let names: Vec<_> = refs.iter().map(|found| found.name().to_owned()).collect();
        names.join(" ")
    };
    format!(
        "{} {:?} {} {} {:?} {} {}",
        page.items[0],
        page.next_page_token,
        names(&all.items),
        names(&all.prefixes),
        all.next_page_token,
        code(folder.list(Some(0), None).await),
        code(folder.list(Some(1001), None).await),
    )
}

#[test]
fn a_list_page_has_references_and_list_all_reads_every_page() {
    let server = Server::new();
    for name in ["a", "b", "c", "d", "e"] {
        server.put(&format!("st/{name}"), name, json!({}));
    }
    assert_eq!(
        case!(&server, lists()),
        format!(
            "gs://{BUCKET}/st/a Some(\"1\") a b c d e inner None storage/invalid-argument storage/invalid-argument"
        )
    );
}

async fn metadata() -> String {
    let reference = object("st/file.txt");
    let change = SettableMetadata {
        content_type: Some("text/x".to_owned()),
        cleared: vec![MetadataField::CacheControl],
        ..SettableMetadata::default()
    };
    let changed = reference.update_metadata(change).await.unwrap();
    let refused = SettableMetadata {
        md5_hash: Some("x".to_owned()),
        ..SettableMetadata::default()
    };
    let refused = code(reference.update_metadata(refused).await);
    let url = code(reference.download_url().await);
    reference.delete().await.unwrap();
    let gone = code(reference.get_metadata().await);
    format!("{:?} {refused} {url} {gone}", changed.content_type)
}

#[test]
fn metadata_changes_clears_and_is_gone_with_its_object() {
    let server = with_file(b"file-bytes");
    assert_eq!(
        case!(&server, metadata()),
        "Some(\"text/x\") storage/invalid-argument storage/no-download-token storage/object-not-found"
    );
    let seen = server.seen();
    let patch = seen.iter().find(|seen| seen.method == "PATCH").unwrap();
    let body: serde_json::Value = serde_json::from_slice(&patch.body).unwrap();
    assert_eq!(
        body,
        json!({ "cacheControl": null, "contentType": "text/x" })
    );
}

async fn read_code() -> String {
    code(object("st/file.txt").get_metadata().await)
}

#[test]
fn an_operation_is_retried_after_a_503_and_a_lost_connection() {
    let server = with_file(b"file-bytes");
    server.once(Seen::is_metadata, || status(503));
    server.once(Seen::is_metadata, lost);
    assert_eq!(case!(&server, read_code()), "none");
    assert_eq!(server.seen().len(), 3);
}

#[test]
fn a_body_that_is_not_json_has_a_storage_code() {
    let server = with_file(b"file-bytes");
    server.always(Seen::is_metadata, || reply(200, &[], "<html>"));
    assert_eq!(case!(&server, read_code()), "storage/unknown");
}

async fn read_limited() -> String {
    let storage = storage();
    storage.set_max_operation_retry_time(Duration::from_secs(3));
    storage.set_max_download_retry_time(Duration::ZERO);
    let reference = storage.r#ref("st/file.txt");
    format!(
        "{} {}",
        code(reference.get_metadata().await),
        code(reference.download().await)
    )
}

#[test]
fn operations_and_downloads_end_at_their_own_retry_times() {
    let server = with_file(b"file-bytes");
    server.always(|seen| seen.method == "GET", || status(503));
    assert_eq!(
        case!(&server, read_limited()),
        "storage/retry-limit-exceeded storage/retry-limit-exceeded"
    );
    let seen = server.seen();
    let downloads = seen.iter().filter(|seen| !seen.is_metadata()).count();
    assert_eq!(downloads, 1);
    assert!(seen.len() > 2);
}

async fn buckets() -> String {
    let storage = storage();
    let app = storage.app();
    let other = FirebaseStorage::with_bucket(app, "gs://other/").unwrap();
    let moved = {
        let options = FirebaseOptions {
            storage_bucket: None,
            emulator: Default::default(),
            ..FirebaseOptions::demo()
        };
        let app = initialize_app(options, "storage-moved").unwrap();
        let missing = code(FirebaseStorage::new(&app));
        let moved = FirebaseStorage::with_bucket(&app, "moved").unwrap();
        moved.connect_emulator("127.0.0.1", 19199);
        let read = code(moved.r#ref("st/file.txt").get_metadata().await);
        format!("{missing} {read}")
    };
    let by_url = storage.ref_from_url("gs://other/x").unwrap();
    format!(
        "{} {} {} {moved} {} {}",
        other.bucket(),
        by_url,
        code(other.r#ref("st/file.txt").get_metadata().await),
        code(FirebaseStorage::with_bucket(app, "gs://other/path")),
        code(storage.ref_from_url("https://example.com/x")),
    )
}

#[test]
fn buckets_have_their_own_urls_and_the_emulator_is_connected_by_call() {
    let server = with_file(b"file-bytes");
    assert_eq!(
        case!(&server, buckets()),
        "other gs://other/x none storage/no-default-bucket none storage/invalid-argument storage/invalid-url"
    );
    let urls: Vec<_> = server.seen().iter().map(|seen| seen.url.clone()).collect();
    assert_eq!(
        urls,
        [
            "http://127.0.0.1:19199/v0/b/moved/o/st%2Ffile.txt",
            "http://127.0.0.1:19199/v0/b/other/o/st%2Ffile.txt",
        ]
    );
}

async fn roots() -> String {
    let root = object("st/file.txt").root();
    format!(
        "{} {} {}",
        code(root.get_metadata().await),
        code_of(root.upload(vec![65], None)).await,
        code(root.write_to_file(&path("root")).finished().await),
    )
}

#[test]
fn the_root_of_a_bucket_is_not_an_object() {
    let server = Server::new();
    assert_eq!(
        case!(&server, roots()),
        "storage/invalid-argument storage/invalid-argument storage/invalid-argument"
    );
    assert!(server.seen().is_empty());
}

async fn tokens() -> String {
    let app = initialize_app(FirebaseOptions::demo(), "storage-tokens").unwrap();
    app.set_auth_token_provider(|_| Box::pin(async { Ok(Some("app-id-token".to_owned())) }));
    app.set_app_check_token_provider(|_| {
        Box::pin(async { Ok(Some("app-check-token".to_owned())) })
    });
    let storage = FirebaseStorage::new(&app).unwrap();
    let reference = storage.r#ref("st/file.txt");
    let read = code(reference.get_metadata().await);
    let written = code_of(reference.upload(vec![65], None)).await;
    format!("{read} {written}")
}

#[test]
fn requests_carry_the_tokens_of_the_app() {
    let server = with_file(b"file-bytes");
    assert_eq!(case!(&server, tokens()), "none none");
    let seen = server.seen();
    assert!(seen.len() > 3);
    for request in seen {
        assert_eq!(
            request.header("Authorization"),
            Some("Firebase app-id-token")
        );
        assert_eq!(
            request.header("X-Firebase-AppCheck"),
            Some("app-check-token")
        );
        assert_eq!(
            request.header("X-Firebase-GMPID"),
            Some("1:000000000000:web:demo-nsh")
        );
    }
}

fn pattern(length: usize) -> Vec<u8> {
    (0..length).map(|index| (index % 251) as u8).collect()
}

async fn files() -> String {
    fs::write(scratch("up.png"), pattern(700_000)).unwrap();
    let reference = object("st/up.png");
    let uploaded = reference.put_file(&format!("file://{}", path("up.png")), None);
    let uploaded = code(uploaded.finished().await);
    let download = reference.write_to_file(&path("down.png"));
    while download.task_snapshot().bytes_transferred < SLICE {
        timer(Duration::from_millis(16)).await;
    }
    let paused = download.pause();
    timer(Duration::from_secs(1)).await;
    let resumed = download.resume();
    let downloaded = download
        .finished()
        .await
        .map(|metadata: ObjectMetadata| metadata.size);
    format!("{uploaded} {paused} {resumed} {downloaded:?}")
}

#[test]
fn a_file_goes_up_and_comes_down_through_a_pause() {
    let server = Server::new();
    server.always(
        |seen| seen.header("Range") == Some("bytes=262144-699999"),
        || late(reply(206, &[], pattern(700_000).split_off(262_144))),
    );
    assert_eq!(case!(&server, files()), "none true true Ok(Some(700000))");
    assert_eq!(server.object("st/up.png"), pattern(700_000));
    assert_eq!(fs::read(scratch("down.png")).unwrap(), pattern(700_000));
    assert!(!scratch("down.png.part").exists());
    let starts = starts(&server);
    assert_eq!(
        starts[0].header("X-Goog-Upload-Header-Content-Type"),
        Some("image/png")
    );
}

async fn cancel_download() -> String {
    fs::write(scratch("kept.txt"), "kept").unwrap();
    let download = object("st/file.txt").write_to_file(&path("kept.txt"));
    while download.task_snapshot().bytes_transferred < SLICE {
        timer(Duration::from_millis(16)).await;
    }
    let part = scratch("kept.txt.part");
    let started = part.exists();
    download.cancel();
    let canceled = code(download.finished().await);
    for _ in 0..1000 {
        if !part.exists() {
            break;
        }
        timer(Duration::from_millis(16)).await;
    }
    let kept = fs::read_to_string(scratch("kept.txt")).unwrap();
    format!("{started} {canceled} {} {kept}", part.exists())
}

#[test]
fn a_canceled_download_leaves_the_file_as_it_was() {
    let server = with_file(&pattern(700_000));
    server.always(
        |seen| {
            seen.header("Range")
                .is_some_and(|range| !range.starts_with("bytes=0-"))
        },
        || late(status(503)),
    );
    assert_eq!(
        case!(&server, cancel_download()),
        "true storage/canceled false kept"
    );
}

async fn missing_files() -> String {
    let reference = object("st/file.txt");
    let nowhere = scratch("nowhere/at-all.txt");
    let folder = scratch("");
    format!(
        "{} {} {} {}",
        code_of(reference.put_file(nowhere.to_str().unwrap(), None)).await,
        code_of(reference.put_file(folder.to_str().unwrap(), None)).await,
        code(
            reference
                .write_to_file(nowhere.to_str().unwrap())
                .finished()
                .await
        ),
        code(
            object("st/none.txt")
                .write_to_file(&path("none.txt"))
                .finished()
                .await
        ),
    )
}

#[test]
fn a_missing_file_has_its_own_code() {
    assert_eq!(
        case!(&with_file(b"file-bytes"), missing_files()),
        "storage/file-not-found storage/file-not-found storage/file-not-found storage/object-not-found"
    );
    assert!(!scratch("none.txt").exists());
    assert!(!scratch("none.txt.part").exists());
}

async fn shrinking() -> String {
    fs::write(scratch("shrinking.bin"), pattern(600_000)).unwrap();
    code_of(object("st/a.bin").put_file(&path("shrinking.bin"), None)).await
}

#[test]
fn a_file_that_shrinks_while_it_uploads_cannot_be_sliced() {
    let server = Server::new();
    server.once(Seen::is_slice, || {
        fs::write(scratch("shrinking.bin"), "short").unwrap();
        reply(200, &[("X-Goog-Upload-Status", "active")], "")
    });
    assert_eq!(case!(&server, shrinking()), "storage/cannot-slice-blob");
}

async fn changed_object() -> String {
    let download = object("st/file.txt").write_to_file(&path("changed.bin"));
    let outcome = code(download.finished().await);
    format!("{outcome} {}", scratch("changed.bin").exists())
}

async fn failed_download() -> String {
    fs::write(scratch("old.txt"), "kept").unwrap();
    let download = object("st/file.txt").write_to_file(&path("old.txt"));
    let outcome = code(download.finished().await);
    let kept = fs::read_to_string(scratch("old.txt")).unwrap();
    format!("{outcome} {kept} {}", scratch("old.txt.part").exists())
}

#[test]
fn a_failed_download_leaves_the_file_as_it_was() {
    let server = with_file(&pattern(700_000));
    server.once(
        |seen| seen.header("Range").is_some(),
        || reply(206, &[("ETag", "one")], pattern(262_144)),
    );
    server.once(
        |seen| {
            seen.header("Range")
                .is_some_and(|range| !range.starts_with("bytes=0-"))
        },
        || reply(206, &[("ETag", "two")], pattern(100)),
    );
    assert_eq!(
        case!(&server, failed_download()),
        "storage/unknown kept false"
    );
}

#[test]
fn an_object_that_changes_while_it_downloads_is_refused() {
    let server = with_file(&pattern(700_000));
    server.once(
        |seen| seen.header("Range").is_some(),
        || reply(206, &[("ETag", "one")], pattern(262_144)),
    );
    server.once(
        |seen| {
            seen.header("Range")
                .is_some_and(|range| !range.starts_with("bytes=0-"))
        },
        || reply(206, &[("ETag", "two")], pattern(100)),
    );
    assert_eq!(case!(&server, changed_object()), "storage/unknown false");
}

struct Copying(String);

impl FirebaseHost for Copying {
    fn call(&self, name: &str, _args: serde_json::Value) -> HostCallFuture {
        let reply = match name {
            "firebase.storage.copyUri" => Ok(json!({ "path": self.0, "size": 5 })),
            other => Err(FirebaseError::new("core/unavailable", other.to_owned())),
        };
        Box::pin(std::future::ready(reply))
    }

    fn post(&self, _name: &str, _args: serde_json::Value) -> Result<(), FirebaseError> {
        Ok(())
    }

    fn capabilities(&self) -> Option<Capabilities> {
        Some(Capabilities {
            protocol: 2,
            features: vec!["files".to_owned()],
            ..Capabilities::default()
        })
    }
}

async fn uploaded_copy() -> String {
    let copy = path("picked.bin");
    fs::write(&copy, "bytes").unwrap();
    set_default_host(Some(Arc::new(Copying(copy.clone()))));
    let done = code_of(object("st/picked.bin").put_file("content://media/1", None)).await;
    set_default_host(None);
    format!("{done} {}", fs::metadata(copy).is_ok())
}

#[test]
fn the_copy_of_a_picked_file_is_deleted_after_the_upload() {
    let server = Server::new();
    assert_eq!(case!(&server, uploaded_copy()), "none false");
    assert_eq!(server.object("st/picked.bin"), b"bytes");
}
