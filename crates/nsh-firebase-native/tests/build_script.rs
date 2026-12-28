#![cfg(not(target_arch = "wasm32"))]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const TARGET: &str = "aarch64-apple-darwin";

fn compile(dir: &Path) -> PathBuf {
    let script = dir.join(format!("build-script{}", env::consts::EXE_SUFFIX));
    let status = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--edition", "2024", "--crate-name", "build_script", "-o"])
        .arg(&script)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("build.rs"))
        .status()
        .unwrap();
    assert!(status.success());
    script
}

fn printed(script: &Path, dir: &Path, archives: &str, require: Option<&str>) -> String {
    fs::write(
        dir.join("apple.lock.json"),
        format!(r#"{{ "archives": {{ {archives} }}, "google": [] }}"#),
    )
    .unwrap();
    let mut command = Command::new(script);
    command
        .env("CARGO_MANIFEST_DIR", dir)
        .env("CARGO_CFG_TARGET_ARCH", "aarch64")
        .env("CARGO_CFG_TARGET_OS", "macos")
        .env("TARGET", TARGET)
        .env("PROFILE", "release")
        .env("CARGO_FEATURE_ANALYTICS", "1")
        .env("NSH_FIREBASE_APPLE_DIR", dir.join("none"))
        .env_remove("NSH_FIREBASE_REQUIRE_NATIVE");
    if let Some(require) = require {
        command.env("NSH_FIREBASE_REQUIRE_NATIVE", require);
    }
    let output = command.output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn a_release_build_needs_the_archives_only_when_the_lock_lists_them() {
    let dir = env::temp_dir().join(format!("nshfb-build-script-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let script = compile(&dir);
    let listed = format!(r#""{TARGET}": {{ "url": "https://x.test/a.zip", "sha256": "00" }}"#);
    let other = r#""aarch64-apple-ios": { "url": "https://x.test/a.zip", "sha256": "00" }"#;
    let failed = |output: String| {
        assert!(output.contains("no Firebase archives for"), "{output}");
        output.contains("cargo::error=")
    };
    assert!(!failed(printed(&script, &dir, "", None)));
    assert!(!failed(printed(&script, &dir, other, None)));
    assert!(failed(printed(&script, &dir, &listed, None)));
    assert!(!failed(printed(&script, &dir, &listed, Some("0"))));
    assert!(failed(printed(&script, &dir, "", Some("1"))));
    fs::remove_dir_all(&dir).unwrap();
}
