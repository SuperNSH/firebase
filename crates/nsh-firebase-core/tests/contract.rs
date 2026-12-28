#[rustfmt::skip]
#[path = "support/wire_decode.rs"]
mod wire_decode;

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::{Map, Value};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn vectors() -> Vec<Value> {
    let mut vectors = Vec::new();
    for product in fs::read_dir(root().join("contract/vectors")).unwrap() {
        for file in fs::read_dir(product.unwrap().path()).unwrap() {
            let text = fs::read_to_string(file.unwrap().path()).unwrap();
            vectors.push(serde_json::from_str(&text).unwrap());
        }
    }
    vectors
}

fn without_nulls(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(name, value)| (name.clone(), without_nulls(value)))
                .collect::<Map<_, _>>(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_nulls).collect()),
        other => other.clone(),
    }
}

fn examples<'a>(vector: &'a Value, key: &str) -> &'a [Value] {
    vector[key].as_array().map_or(&[], Vec::as_slice)
}

#[test]
fn every_vector_survives_the_generated_structs() {
    let vectors = vectors();
    assert!(vectors.len() > 100);
    for vector in &vectors {
        let name = vector["name"].as_str().unwrap();
        for args in examples(vector, "args") {
            let decoded = wire_decode::args(name, args.clone()).expect(name);
            assert_eq!(without_nulls(&decoded), without_nulls(args), "{name} args");
        }
        for reply in examples(vector, "replies") {
            let decoded = wire_decode::reply(name, reply.clone()).expect(name);
            assert_eq!(
                without_nulls(&decoded),
                without_nulls(reply),
                "{name} reply"
            );
        }
        for payload in examples(vector, "payloads") {
            let decoded = wire_decode::event(name, payload.clone()).expect(name);
            assert_eq!(without_nulls(&decoded), without_nulls(payload), "{name}");
        }
    }
}

#[test]
fn a_cleared_field_travels_as_null() {
    let cleared = serde_json::json!({ "userId": null });
    let decoded = wire_decode::args("firebase.analytics.setUserId", cleared.clone()).unwrap();
    assert_eq!(decoded, cleared);
}

#[test]
fn every_error_vector_crosses_a_0_2_0_host_channel() {
    for vector in vectors() {
        for error in examples(&vector, "errors") {
            let failure = nsh_firebase_core::FirebaseError::from_host_code(
                "ERR_NSH_HOST_ERROR",
                format!("nshfb2:{error}"),
            );
            assert_eq!(Some(failure.code.as_str()), error["code"].as_str());
        }
    }
}

#[test]
fn generated_files_match_the_contract() {
    if std::env::var_os("CI").is_none() {
        return;
    }
    let output = Command::new("node")
        .args(["contract/generate.ts", "--check"])
        .current_dir(root())
        .output()
        .expect("node runs the contract generator");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn the_generated_swift_compiles() {
    if std::env::var_os("CI").is_none() {
        return;
    }
    let bridge = root().join("native/ios/NshFirebase/Sources/NshFirebaseBridge");
    let output = Command::new("swiftc")
        .arg("-typecheck")
        .arg(bridge.join("Wire.gen.swift"))
        .arg(bridge.join("FirebaseProduct.swift"))
        .output()
        .expect("swiftc runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn the_generated_java_compiles() {
    if std::env::var_os("CI").is_none() {
        return;
    }
    let classes = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wire-java");
    let output = Command::new("javac")
        .arg("-d")
        .arg(classes)
        .arg("-sourcepath")
        .arg(root().join("crates/nsh-firebase-core/tests/support"))
        .arg(root().join("native/android/bridge/src/main/java/dev/nsh/firebase/Wire.java"))
        .output()
        .expect("javac runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
