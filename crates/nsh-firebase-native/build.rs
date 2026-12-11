use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const SDK_VERSION: &str = include_str!("apple.version");

const PRODUCTS: &[(&str, &[&str])] = &[
    (
        "CARGO_FEATURE_ANALYTICS",
        &[
            "NshFirebaseAnalytics",
            "FirebaseAnalytics",
            "FirebaseAnalyticsTarget",
            "FirebaseAnalyticsWrapper",
            "GoogleAppMeasurement",
            "GoogleAppMeasurementTarget",
            "GoogleAppMeasurementIdentitySupport",
            "GoogleAdsOnDeviceConversion",
            "GoogleAdsOnDeviceConversionTarget",
        ],
    ),
    (
        "CARGO_FEATURE_CRASHLYTICS",
        &[
            "NshFirebaseCrashlytics",
            "FirebaseCrashlytics",
            "FirebaseCrashlyticsSwift",
            "FirebaseRemoteConfigInterop",
            "FirebaseSessions",
            "FirebaseSessionsObjC",
        ],
    ),
    (
        "CARGO_FEATURE_MESSAGING",
        &["NshFirebaseMessaging", "FirebaseMessaging"],
    ),
];

const FRAMEWORKS: &[&str] = &[
    "CFNetwork",
    "CoreTelephony",
    "Foundation",
    "Network",
    "Security",
    "StoreKit",
    "SystemConfiguration",
    "UIKit",
    "UserNotifications",
];

fn main() {
    println!("cargo:rustc-check-cfg=cfg(nshfb_apple)");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=apple.version");
    println!("cargo:rerun-if-env-changed=NSH_FIREBASE_APPLE_DIR");
    println!("cargo:rerun-if-env-changed=NSH_FIREBASE_REQUIRE_NATIVE");
    if variable("CARGO_CFG_TARGET_OS") != "ios" || variable("CARGO_CFG_TARGET_ABI") == "macabi" {
        return;
    }
    let target = variable("TARGET");
    let archives = archives_dir().map(|root| root.join(&target));
    if let Some(dir) = &archives {
        println!("cargo:rerun-if-changed={}", dir.display());
    }
    match archives.filter(|dir| dir.join("libNshFirebaseBridge.a").is_file()) {
        Some(dir) => link(&dir, &target),
        None => missing(&target),
    }
}

fn variable(name: &str) -> String {
    env::var(name).unwrap_or_default()
}

fn archives_dir() -> Option<PathBuf> {
    if let Some(dir) = env::var_os("NSH_FIREBASE_APPLE_DIR") {
        return Some(dir.into());
    }
    Some(
        PathBuf::from(env::var_os("HOME")?)
            .join("Library/Caches/nsh-firebase/apple")
            .join(SDK_VERSION.trim()),
    )
}

fn missing(target: &str) {
    let message = format!(
        "no Firebase archives for {target}: run scripts/native/build-apple.sh {target}, or set NSH_FIREBASE_APPLE_DIR"
    );
    if variable("NSH_FIREBASE_REQUIRE_NATIVE") == "broken" {
        println!("cargo::error={message}");
    } else {
        println!("cargo:warning={message}");
    }
}

fn link(dir: &Path, target: &str) {
    let left_out: Vec<&str> = PRODUCTS
        .iter()
        .filter(|(feature, _)| env::var_os(feature).is_none())
        .flat_map(|(_, modules)| modules.iter().copied())
        .collect();
    println!("cargo:rustc-cfg=nshfb_apple");
    println!("cargo:rustc-link-search=native={}", dir.display());
    for module in modules_in(dir) {
        if !left_out.contains(&module.as_str()) {
            println!("cargo:rustc-link-lib=static:+whole-archive,-bundle={module}");
        }
    }
    for framework in FRAMEWORKS {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    for library in ["c++", "sqlite3", "z"] {
        println!("cargo:rustc-link-lib={library}");
    }
    let (platform, compiler_runtime) = if target == "aarch64-apple-ios" {
        ("iphoneos", "clang_rt.ios")
    } else {
        ("iphonesimulator", "clang_rt.iossim")
    };
    let sdk = run(&["--sdk", platform, "--show-sdk-path"]);
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    let swiftc = PathBuf::from(run(&["--sdk", platform, "--find", "swiftc"]));
    if let Some(toolchain) = swiftc.parent().and_then(Path::parent) {
        println!(
            "cargo:rustc-link-search=native={}",
            toolchain.join("lib/swift").join(platform).display()
        );
    }
    let resources = run(&["--sdk", platform, "clang", "--print-resource-dir"]);
    println!("cargo:rustc-link-search=native={resources}/lib/darwin");
    println!("cargo:rustc-link-lib={compiler_runtime}");
}

fn modules_in(dir: &Path) -> Vec<String> {
    let mut modules: Vec<String> = fs::read_dir(dir)
        .expect("read the Firebase archive directory")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|name| Some(name.strip_prefix("lib")?.strip_suffix(".a")?.to_owned()))
        .collect();
    modules.sort();
    modules
}

fn run(args: &[&str]) -> String {
    let output = Command::new("xcrun")
        .args(args)
        .output()
        .expect("run xcrun");
    assert!(output.status.success(), "xcrun {args:?} failed");
    String::from_utf8(output.stdout)
        .expect("xcrun printed UTF-8")
        .trim()
        .to_owned()
}
