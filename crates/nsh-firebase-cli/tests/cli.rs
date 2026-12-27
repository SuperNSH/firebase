use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde_json::{Value, json};
use tempfile::TempDir;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<resources>
    <string name="gcm_defaultSenderId" translatable="false">123456789012</string>
    <string name="google_api_key" translatable="false">AIzaSyFAKE-nsh-firebase-demo-0000000000</string>
    <string name="google_app_id" translatable="false">1:123456789012:android:abc123def456</string>
    <string name="google_crash_reporting_api_key" translatable="false">AIzaSyFAKE-nsh-firebase-demo-0000000000</string>
    <string name="google_storage_bucket" translatable="false">demo-nsh.appspot.com</string>
    <string name="project_id" translatable="false">demo-nsh</string>
</resources>
"#;

const LIBRARIES: &[&str] = &[
    "com.google.android.gms:play-services-base:18.10.1",
    "com.google.firebase:firebase-installations:20.0.0",
    "com.google.firebase:firebase-analytics:24.0.0",
    "com.google.firebase:firebase-appcheck:20.0.0",
    "com.google.firebase:firebase-appcheck-debug:20.0.0",
    "com.google.firebase:firebase-appcheck-playintegrity:20.0.0",
    "com.google.firebase:firebase-appcheck-recaptcha:20.0.0",
    "com.google.firebase:firebase-crashlytics:21.0.1",
    "com.google.firebase:firebase-crashlytics-ndk:21.0.1",
    "com.google.firebase:firebase-messaging:26.0.1",
    "com.google.firebase:firebase-config:24.0.1",
];

struct Project {
    dir: TempDir,
}

impl Project {
    fn new(config: &Value) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = Self { dir };
        project.write("app/nsh.json", &config.to_string());
        project
    }

    fn default_app() -> Self {
        Self::new(&app(&[]))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    fn config(&self) -> Value {
        serde_json::from_str(&self.read("app/nsh.json")).unwrap()
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_nsh-firebase"))
            .args(arguments)
            .current_dir(self.path("app"))
            .env("NSH_FIREBASE_APPLE_DIR", self.path("apple"))
            .output()
            .unwrap()
    }

    fn setup(&self, extra: &[&str]) -> Output {
        let services = fixture("google-services.json");
        let plist = fixture("GoogleService-Info.plist");
        let mut arguments = vec![
            "setup",
            "--google-services",
            services.to_str().unwrap(),
            "--plist",
            plist.to_str().unwrap(),
        ];
        arguments.extend(extra);
        self.run(&arguments)
    }

    fn repository(&self) -> String {
        for library in LIBRARIES {
            let parts: Vec<&str> = library.split(':').collect();
            let [group, artifact, version] = parts[..] else {
                unreachable!()
            };
            let base = format!(
                "maven/{}/{artifact}/{version}/{artifact}-{version}",
                group.replace('.', "/")
            );
            self.write(
                &format!("{base}.pom"),
                &format!(
                    "<project><groupId>{group}</groupId><artifactId>{artifact}</artifactId>\
                     <version>{version}</version><packaging>aar</packaging></project>"
                ),
            );
            self.write(&format!("{base}.aar"), library);
        }
        format!("file://{}", self.path("maven").display())
    }
}

fn app(features: &[&str]) -> Value {
    json!({
        "name": "Demo",
        "id": "dev.nsh.firebase.host",
        "dependencies": {
            "nsh-firebase-native": { "path": "../native", "features": features },
        },
    })
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

#[track_caller]
fn succeeded(output: &Output) {
    assert!(output.status.success(), "{}", said(output));
}

#[track_caller]
fn failed(output: &Output, with: &str) {
    assert!(!output.status.success(), "{}", said(output));
    assert!(said(output).contains(with), "{}", said(output));
}

fn said(output: &Output) -> String {
    let text = [&output.stdout[..], &output.stderr[..]].concat();
    String::from_utf8_lossy(&text).into_owned()
}

#[test]
fn setup_turns_the_fixtures_into_settings() {
    let project = Project::default_app();
    succeeded(&project.setup(&["--offline"]));
    let options = json!({
        "apiKey": "AIzaSyFAKE-nsh-firebase-demo-0000000000",
        "appId": "1:123456789012:ios:abc123def456",
        "bundleId": "dev.nsh.firebase.host",
        "messagingSenderId": "123456789012",
        "projectId": "demo-nsh",
        "storageBucket": "demo-nsh.appspot.com",
    });
    let mut expected = app(&[]);
    for platform in ["ios", "macos"] {
        expected[platform] = json!({ "infoPlist": { "NSHFirebaseOptions": options } });
    }
    assert_eq!(project.config(), expected);
    assert_eq!(project.read("app/android/res/values/nsh_firebase.xml"), XML);
}

#[test]
fn setup_finds_the_files_in_the_app() {
    let project = Project::default_app();
    for name in ["google-services.json", "GoogleService-Info.plist"] {
        fs::copy(fixture(name), project.path("app").join(name)).unwrap();
    }
    succeeded(&project.run(&["setup", "--offline"]));
    assert_eq!(project.read("app/android/res/values/nsh_firebase.xml"), XML);
    assert!(project.config()["ios"]["infoPlist"]["NSHFirebaseOptions"].is_object());
}

#[test]
fn setup_twice_changes_nothing() {
    let project = Project::new(&app(&["phone-auth"]));
    succeeded(&project.setup(&["--offline"]));
    let first = project.read("app/nsh.json");
    succeeded(&project.setup(&["--offline"]));
    assert_eq!(project.read("app/nsh.json"), first);
}

#[test]
fn phone_auth_claims_its_scheme() {
    let project = Project::new(&app(&["phone-auth"]));
    succeeded(&project.setup(&["--offline"]));
    assert_eq!(
        project.config()["schemes"],
        json!(["app-1-123456789012-ios-abc123def456"])
    );
}

#[test]
fn the_flags_of_firebase_json_are_written_and_removed() {
    let project = Project::default_app();
    let flags = json!({ "react-native": {
        "analytics_auto_collection_enabled": false,
        "google_analytics_adid_collection_enabled": false,
        "messaging_android_notification_channel_id": "it's \"news\"",
        "android_task_executor_maximum_pool_size": 10,
    }});
    project.write("app/firebase.json", &flags.to_string());
    let output = project.setup(&["--offline"]);
    succeeded(&output);
    assert!(said(&output).contains("android_task_executor_maximum_pool_size is ignored"));
    let plist = &project.config()["ios"]["infoPlist"];
    assert_eq!(plist["FIREBASE_ANALYTICS_COLLECTION_ENABLED"], json!(false));
    let xml = project.read("app/android/res/values/nsh_firebase_flags.xml");
    for line in [
        r#"<bool name="nsh_firebase_analytics_adid_collection_enabled">false</bool>"#,
        r#"<string name="nsh_firebase_messaging_notification_channel_id">it\'s \"news\"</string>"#,
    ] {
        assert!(xml.contains(line), "{xml}");
    }
    let own = r#"<meta-data android:name="own" android:value="1"/>"#;
    let mut config = project.config();
    let entries = config["android"]["application"].as_array_mut().unwrap();
    assert_eq!(
        *entries,
        [
            r#"<meta-data android:name="firebase_analytics_collection_enabled" android:value="false"/>"#
        ]
    );
    entries.push(json!(own));
    project.write("app/nsh.json", &config.to_string());
    project.write("app/firebase.json", "{}");
    succeeded(&project.setup(&["--offline"]));
    assert_eq!(project.config()["android"]["application"], json!([own]));
    let plist = project.config()["ios"]["infoPlist"].clone();
    assert!(plist.get("FIREBASE_ANALYTICS_COLLECTION_ENABLED").is_none());
    assert!(
        !project
            .path("app/android/res/values/nsh_firebase_flags.xml")
            .exists()
    );
}

#[test]
fn a_config_file_of_another_app_is_refused() {
    let mut config = app(&[]);
    config["id"] = json!("com.example.other");
    let project = Project::new(&config);
    let services = fixture("google-services.json");
    let plist = fixture("GoogleService-Info.plist");
    failed(
        &project.run(&[
            "setup",
            "--offline",
            "--google-services",
            services.to_str().unwrap(),
        ]),
        "no client for `com.example.other`",
    );
    failed(
        &project.run(&["setup", "--offline", "--plist", plist.to_str().unwrap()]),
        "the app is `com.example.other`",
    );
    assert_eq!(project.config(), config);
}

#[test]
fn a_broken_config_file_is_refused_without_its_contents() {
    let project = Project::default_app();
    project.write("bad.json", r#"{"api_key": "AIzaSECRET""#);
    let bad = project.path("bad.json");
    for option in ["--google-services", "--plist", "--firebase-json"] {
        let output = project.run(&["setup", "--offline", option, bad.to_str().unwrap()]);
        failed(&output, "bad.json is not");
        assert!(!said(&output).contains("AIzaSECRET"), "{}", said(&output));
    }
}

#[test]
fn an_unknown_feature_is_refused() {
    let project = Project::new(&app(&["telepathy"]));
    failed(&project.setup(&["--offline"]), "no feature `telepathy`");
}

#[test]
fn a_rust_app_lists_its_features_in_cargo_toml() {
    let project = Project::new(&json!({ "name": "Demo", "id": "dev.nsh.firebase.host" }));
    project.write(
        "app/Cargo.toml",
        "[dependencies]\nnsh-firebase-native = { path = \"x\", default-features = false, features = [\"phone-auth\"] }\n",
    );
    succeeded(&project.setup(&["--offline"]));
    assert!(project.config()["schemes"].is_array());
}

#[test]
fn setup_vendors_the_android_libraries_once() {
    let project = Project::default_app();
    let repository = project.repository();
    succeeded(&project.setup(&["--repository", &repository]));
    let record: Value =
        serde_json::from_str(&project.read("app/android/maven/maven.json")).unwrap();
    assert_eq!(record["libraries"], json!(LIBRARIES));
    let listed = project.config()["android"]["libraries"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(listed, LIBRARIES.len());
    let again = project.setup(&["--repository", "file:///nowhere"]);
    succeeded(&again);
    assert!(said(&again).contains("up to date"), "{}", said(&again));
}

#[test]
fn setup_strips_the_kotlin_modules_of_the_android_libraries() {
    let project = Project::default_app();
    let repository = project.repository();
    let mut jar = ZipWriter::new(Cursor::new(Vec::new()));
    for name in ["a/B.class", "META-INF/shared.kotlin_module"] {
        jar.start_file(name, SimpleFileOptions::default()).unwrap();
        jar.write_all(name.as_bytes()).unwrap();
    }
    let jar = jar.finish().unwrap().into_inner();
    let mut aar = ZipWriter::new(Cursor::new(Vec::new()));
    aar.start_file("classes.jar", SimpleFileOptions::default())
        .unwrap();
    aar.write_all(&jar).unwrap();
    let aar = aar.finish().unwrap().into_inner();
    let published =
        "maven/com/google/firebase/firebase-messaging/26.0.1/firebase-messaging-26.0.1.aar";
    fs::write(project.path(published), aar).unwrap();
    succeeded(&project.setup(&["--repository", &repository]));
    let vendored = "app/android/maven/com.google.firebase/firebase-messaging-26.0.1.aar";
    let mut aar = ZipArchive::new(fs::File::open(project.path(vendored)).unwrap()).unwrap();
    let mut jar = Vec::new();
    aar.by_name("classes.jar")
        .unwrap()
        .read_to_end(&mut jar)
        .unwrap();
    let jar = ZipArchive::new(Cursor::new(jar)).unwrap();
    assert_eq!(jar.len(), 1);
}

#[test]
fn setup_keeps_the_apps_own_libraries_and_drops_what_it_no_longer_needs() {
    let project = Project::default_app();
    let repository = project.repository();
    succeeded(&project.setup(&["--repository", &repository]));
    project.write(
        "app/firebase.json",
        r#"{"nsh-firebase":{"crashlytics_ndk_enabled":false}}"#,
    );
    let mut record: Value =
        serde_json::from_str(&project.read("app/android/maven/maven.json")).unwrap();
    record["libraries"]
        .as_array_mut()
        .unwrap()
        .push(json!("com.example:own:1.0"));
    project.write("app/android/maven/maven.json", &record.to_string());
    let base = "maven/com/example/own/1.0/own-1.0";
    project.write(
        &format!("{base}.pom"),
        "<project><groupId>com.example</groupId><artifactId>own</artifactId><version>1.0</version></project>",
    );
    project.write(&format!("{base}.jar"), "jar");
    succeeded(&project.setup(&["--repository", &repository]));
    let record: Value =
        serde_json::from_str(&project.read("app/android/maven/maven.json")).unwrap();
    let libraries = record["libraries"].to_string();
    assert!(libraries.contains("com.example:own:1.0"), "{libraries}");
    assert!(!libraries.contains("crashlytics-ndk"), "{libraries}");
}

#[test]
fn setup_copies_the_page_host() {
    let project = Project::default_app();
    project.write("host.js", "export function createHost() {}");
    let host = project.path("host.js");
    succeeded(&project.setup(&["--offline", "--web-host", host.to_str().unwrap()]));
    assert_eq!(
        project.config()["web"]["host"],
        json!("./nsh-firebase-host.js")
    );
    assert!(
        project
            .read("app/nsh-firebase-host.js")
            .contains("createHost")
    );
    let connect = project.config()["web"]["connect"].to_string();
    assert!(connect.contains("\"*.google-analytics.com\""), "{connect}");
}

#[test]
fn setup_adds_the_entitlements_of_the_apple_sheets() {
    let project = Project::new(&app(&["auth-ui"]));
    let output = project.setup(&["--offline"]);
    succeeded(&output);
    assert!(!said(&output).contains("provisioning profile"));
    let config = project.config();
    assert_eq!(
        config["ios"]["entitlements"]["com.apple.developer.applesignin"],
        json!(["Default"]),
        "{config}"
    );
    assert!(
        config["ios"]["entitlements"]
            .get("com.apple.developer.game-center")
            .is_none(),
        "{config}"
    );
    assert!(
        config["macos"]["entitlements"]
            .get("com.apple.developer.applesignin")
            .is_none(),
        "{config}"
    );
    let check = project.run(&["check", "--platform", "macos"]);
    assert!(
        !said(&check).contains("com.apple.developer.applesignin"),
        "{}",
        said(&check)
    );
    assert!(
        said(&check).contains("macos_apple_sign_in"),
        "{}",
        said(&check)
    );
    project.write(
        "app/firebase.json",
        r#"{"nsh-firebase":{"game_center_enabled":true}}"#,
    );
    succeeded(&project.setup(&["--offline"]));
    assert_eq!(
        project.config()["ios"]["entitlements"]["com.apple.developer.game-center"],
        json!(true)
    );
    let mut config = project.config();
    config["ios"]["entitlements"] = json!({});
    project.write("app/nsh.json", &config.to_string());
    failed(
        &project.run(&["check", "--platform", "ios"]),
        "com.apple.developer.applesignin",
    );
}

#[test]
fn setup_adds_apple_sign_in_to_macos_only_when_asked() {
    let project = Project::new(&app(&["auth-ui"]));
    project.write(
        "app/firebase.json",
        r#"{"nsh-firebase":{"macos_apple_sign_in":true}}"#,
    );
    let output = project.setup(&["--offline"]);
    succeeded(&output);
    let text = said(&output);
    let needs: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("provisioning profile"))
        .collect();
    assert_eq!(needs.len(), 1, "{text}");
    let mut config = project.config();
    for platform in ["ios", "macos"] {
        assert_eq!(
            config[platform]["entitlements"]["com.apple.developer.applesignin"],
            json!(["Default"]),
            "{config}"
        );
    }
    config["macos"]["entitlements"] = json!({});
    project.write("app/nsh.json", &config.to_string());
    failed(
        &project.run(&["check", "--platform", "macos"]),
        "com.apple.developer.applesignin",
    );
}

#[test]
fn check_wants_the_android_bridge() {
    let project = Project::default_app();
    project.write(
        "native/Cargo.toml",
        "[package]\nname = \"nsh-firebase-native\"\n",
    );
    let repository = project.repository();
    succeeded(&project.setup(&["--repository", &repository]));
    failed(
        &project.run(&["check", "--platform", "android"]),
        "nsh-firebase-bridge.aar",
    );
    project.write("native/android/nsh-firebase-bridge.aar", "bridge");
    succeeded(&project.run(&["check", "--platform", "android"]));
}

#[test]
fn check_covers_the_macos_archives() {
    let project = Project::default_app();
    failed(
        &project.run(&["check", "--platform", "macos"]),
        "macOS has no Firebase archives for aarch64-apple-darwin",
    );
}

#[cfg(unix)]
#[test]
fn build_apple_finds_the_checkout_of_a_cargo_dependency() {
    use std::os::unix::fs::PermissionsExt;

    let project = Project::new(&json!({ "name": "Demo", "id": "dev.nsh.firebase.host" }));
    project.write(
        "app/Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n\n\
         [dependencies]\nnsh-firebase-native = { path = \"../checkout/crates/nsh-firebase-native\" }\n",
    );
    project.write("app/src/lib.rs", "");
    project.write(
        "checkout/crates/nsh-firebase-native/Cargo.toml",
        "[package]\nname = \"nsh-firebase-native\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    project.write("checkout/crates/nsh-firebase-native/src/lib.rs", "");
    project.write(
        "checkout/scripts/native/build-apple.sh",
        "#!/bin/sh\necho \"built $1\" >> \"$(dirname \"$0\")/built\"\n",
    );
    let script = project.path("checkout/scripts/native/build-apple.sh");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let repository = project.repository();
    succeeded(&project.setup(&[
        "--repository",
        &repository,
        "--build-apple",
        "--target",
        "aarch64-apple-darwin",
    ]));
    assert_eq!(
        project.read("checkout/scripts/native/built"),
        "built aarch64-apple-darwin\n"
    );
}

#[test]
fn check_passes_after_setup_and_names_what_is_missing() {
    let project = Project::new(&app(&["auth-session"]));
    let output = project.run(&["check"]);
    for problem in [
        "Android has no nsh_firebase.xml",
        "Android has no com.google.firebase:firebase-messaging:26.0.1",
        "iOS has no NSHFirebaseOptions",
        "iOS has no Firebase archives for aarch64-apple-ios-sim",
        "auth-session needs a scheme",
    ] {
        failed(&output, problem);
    }
    let mut config = app(&["auth-session"]);
    config["schemes"] = json!(["demo"]);
    project.write("app/nsh.json", &config.to_string());
    let repository = project.repository();
    for triple in ["aarch64-apple-ios", "aarch64-apple-ios-sim"] {
        project.write(&format!("apple/{triple}/libNshFirebaseBridge.a"), "bridge");
    }
    project.write("native/android/nsh-firebase-bridge.aar", "bridge");
    succeeded(&project.setup(&["--repository", &repository]));
    succeeded(&project.run(&["check"]));
    let maven = project.path("app/android/maven/com.google.firebase");
    for file in fs::read_dir(maven).unwrap() {
        let path = file.unwrap().path();
        if path.to_string_lossy().contains("firebase-messaging") {
            fs::remove_file(path).unwrap();
        }
    }
    failed(
        &project.run(&["check"]),
        "Android has no com.google.firebase:firebase-messaging:26.0.1",
    );
    succeeded(&project.run(&["check", "--platform", "ios"]));
}

#[test]
fn check_wants_the_phone_auth_scheme() {
    let project = Project::new(&app(&["phone-auth"]));
    succeeded(&project.setup(&["--offline"]));
    let mut config = project.config();
    config["schemes"] = json!([]);
    project.write("app/nsh.json", &config.to_string());
    failed(
        &project.run(&["check"]),
        "phone sign-in needs the scheme app-1-123456789012-ios-abc123def456",
    );
}

#[test]
fn check_wants_the_hosts_the_app_uses() {
    let mut config = app(&[]);
    config["capabilities"] = json!({ "network": { "hosts": ["securetoken.googleapis.com"] } });
    let project = Project::new(&config);
    project.write(
        "app/App.tsx",
        r#"import { getAuth } from "nsh-firebase/auth";"#,
    );
    let output = project.run(&["check"]);
    failed(
        &output,
        "nsh-firebase/auth needs identitytoolkit.googleapis.com",
    );
    assert!(
        !said(&output).contains("needs securetoken"),
        "{}",
        said(&output)
    );
    assert!(!said(&output).contains("firestore"), "{}", said(&output));
}

#[test]
fn upload_symbols_runs_the_firebase_cli_for_android() {
    let project = Project::default_app();
    fs::create_dir(project.path("app/symbols")).unwrap();
    let upload =
        |id: &str| project.run(&["upload-symbols", "android", "--dry-run", "--app-id", id]);
    let output = upload("1:123456789012:android:abc123def456");
    succeeded(&output);
    assert!(said(&output).contains(
        "firebase crashlytics:symbols:upload --app=1:123456789012:android:abc123def456 symbols"
    ));
    failed(
        &upload("1:123456789012:ios:abc123def456"),
        "not the id of an Android app",
    );
}

#[test]
fn upload_symbols_makes_a_dsym_for_ios() {
    let project = Project::default_app();
    project.write(
        "app/Demo.app/Info.plist",
        r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Demo</string></dict></plist>"#,
    );
    let plist = fixture("GoogleService-Info.plist");
    let output = project.run(&[
        "upload-symbols",
        "ios",
        "--dry-run",
        "--app",
        "Demo.app",
        "--plist",
        plist.to_str().unwrap(),
    ]);
    succeeded(&output);
    assert!(
        said(&output).contains("dsymutil Demo.app"),
        "{}",
        said(&output)
    );
    assert!(
        said(&output).contains("upload-symbols -gsp"),
        "{}",
        said(&output)
    );
    assert!(said(&output).contains("-p ios"), "{}", said(&output));
}

#[test]
fn upload_symbols_makes_a_dsym_for_macos() {
    let project = Project::default_app();
    project.write(
        "app/Demo.app/Contents/Info.plist",
        r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Demo</string></dict></plist>"#,
    );
    let plist = fixture("GoogleService-Info.plist");
    let output = project.run(&[
        "upload-symbols",
        "macos",
        "--dry-run",
        "--app",
        "Demo.app",
        "--plist",
        plist.to_str().unwrap(),
    ]);
    succeeded(&output);
    for part in [
        "dsymutil Demo.app",
        "MacOS",
        "upload-symbols -gsp",
        "-p mac",
    ] {
        assert!(said(&output).contains(part), "{}", said(&output));
    }
}
