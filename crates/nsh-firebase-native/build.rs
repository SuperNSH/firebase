use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const SDK_VERSION: &str = include_str!("apple.version");

struct Product {
    feature: &'static str,
    cfg: &'static str,
    archive: &'static str,
    modules: &'static [&'static str],
    frameworks: &'static [&'static str],
}

const PRODUCTS: &[Product] = &[
    Product {
        feature: "ANALYTICS",
        cfg: "nshfb_analytics",
        archive: "NshFirebaseAnalytics",
        modules: &[
            "FirebaseAnalytics",
            "FirebaseAnalyticsTarget",
            "FirebaseAnalyticsWrapper",
            "GoogleAdsOnDeviceConversion",
            "GoogleAdsOnDeviceConversionTarget",
            "GoogleAppMeasurement",
            "GoogleAppMeasurementIdentitySupport",
            "GoogleAppMeasurementTarget",
        ],
        frameworks: &[],
    },
    Product {
        feature: "APP_CHECK",
        cfg: "nshfb_app_check",
        archive: "NshFirebaseAppCheck",
        modules: &["AppCheckCore", "FirebaseAppCheck"],
        frameworks: &["DeviceCheck"],
    },
    Product {
        feature: "APP_DISTRIBUTION",
        cfg: "nshfb_app_distribution",
        archive: "NshFirebaseAppDistribution",
        modules: &["FirebaseAppDistribution", "FirebaseAppDistributionTarget"],
        frameworks: &["AuthenticationServices", "SafariServices"],
    },
    Product {
        feature: "AUTH_UI",
        cfg: "nshfb_auth_ui",
        archive: "NshFirebaseAuthUi",
        modules: &[],
        frameworks: &["AuthenticationServices", "GameKit"],
    },
    Product {
        feature: "CRASHLYTICS",
        cfg: "nshfb_crashlytics",
        archive: "NshFirebaseCrashlytics",
        modules: &[
            "FirebaseCrashlytics",
            "FirebaseCrashlyticsSwift",
            "FirebaseRemoteConfigInterop",
            "FirebaseSessions",
            "FirebaseSessionsObjC",
        ],
        frameworks: &[],
    },
    Product {
        feature: "IN_APP_MESSAGING",
        cfg: "nshfb_in_app_messaging",
        archive: "NshFirebaseInAppMessaging",
        modules: &[
            "FirebaseABTesting",
            "FirebaseInAppMessaging",
            "FirebaseInAppMessagingInternal",
            "FirebaseInAppMessagingTarget",
            "FirebaseInAppMessaging_iOS",
        ],
        frameworks: &[],
    },
    Product {
        feature: "MESSAGING",
        cfg: "nshfb_messaging",
        archive: "NshFirebaseMessaging",
        modules: &["FirebaseMessaging"],
        frameworks: &[],
    },
    Product {
        feature: "PERF",
        cfg: "nshfb_perf",
        archive: "NshFirebasePerf",
        modules: &[
            "FirebaseABTesting",
            "FirebasePerformance",
            "FirebasePerformanceTarget",
            "FirebaseRemoteConfigInternal",
            "FirebaseRemoteConfigInterop",
            "FirebaseSessions",
            "FirebaseSessionsObjC",
        ],
        frameworks: &["QuartzCore"],
    },
    Product {
        feature: "PHONE_AUTH",
        cfg: "nshfb_phone_auth",
        archive: "NshFirebasePhoneAuth",
        modules: &[
            "FirebaseAuth",
            "FirebaseAuthInternal",
            "GTMSessionFetcherCore",
            "RecaptchaInterop",
        ],
        frameworks: &["AuthenticationServices", "SafariServices", "WebKit"],
    },
    Product {
        feature: "REMOTE_CONFIG",
        cfg: "nshfb_remote_config",
        archive: "NshFirebaseRemoteConfig",
        modules: &[
            "FirebaseABTesting",
            "FirebaseRemoteConfig",
            "FirebaseRemoteConfigInternal",
            "FirebaseRemoteConfigInterop",
            "FirebaseSharedSwift",
        ],
        frameworks: &[],
    },
];

impl Product {
    fn is_wanted(&self) -> bool {
        has_feature(self.feature)
    }

    fn owns(&self, module: &str) -> bool {
        self.archive == module || self.modules.contains(&module)
    }
}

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
    println!("cargo:rustc-check-cfg=cfg(nshfb_session)");
    println!("cargo:rustc-check-cfg=cfg(nshfb_secure)");
    for product in PRODUCTS {
        println!("cargo:rustc-check-cfg=cfg({})", product.cfg);
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=apple.version");
    println!("cargo:rerun-if-env-changed=NSH_FIREBASE_APPLE_DIR");
    println!("cargo:rerun-if-env-changed=NSH_FIREBASE_REQUIRE_NATIVE");
    if variable("CARGO_CFG_TARGET_ARCH") != "wasm32" {
        for (feature, cfg) in [
            ("AUTH_SESSION", "nshfb_session"),
            ("SECURE_STORE", "nshfb_secure"),
        ] {
            if has_feature(feature) {
                println!("cargo:rustc-cfg={cfg}");
            }
        }
    }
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

fn has_feature(name: &str) -> bool {
    env::var_os(format!("CARGO_FEATURE_{name}")).is_some()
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
        "no Firebase archives for {target}: run nsh-firebase setup --target {target}, or set NSH_FIREBASE_APPLE_DIR"
    );
    if variable("NSH_FIREBASE_REQUIRE_NATIVE") == "1" {
        println!("cargo::error={message}");
    } else {
        println!("cargo:warning={message}");
    }
}

fn is_left_out(module: &str) -> bool {
    let mut owners = PRODUCTS
        .iter()
        .filter(|product| product.owns(module))
        .peekable();
    owners.peek().is_some() && !owners.any(Product::is_wanted)
}

fn link(dir: &Path, target: &str) {
    println!("cargo:rustc-cfg=nshfb_apple");
    println!("cargo:rustc-link-search=native={}", dir.display());
    let modules = modules_in(dir);
    for module in modules.iter().filter(|module| !is_left_out(module)) {
        println!("cargo:rustc-link-lib=static:+whole-archive,-bundle={module}");
    }
    for product in PRODUCTS.iter().filter(|product| product.is_wanted()) {
        if !modules.iter().any(|module| module == product.archive) {
            println!(
                "cargo:warning=the Firebase archives hold no {}",
                product.archive
            );
            continue;
        }
        println!("cargo:rustc-cfg={}", product.cfg);
        for framework in product.frameworks {
            println!("cargo:rustc-link-lib=framework={framework}");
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
