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
    on_macos: bool,
    modules: &'static [&'static str],
    frameworks: &'static [&'static str],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Platform {
    Ios,
    Macos,
}

const PRODUCTS: &[Product] = &[
    Product {
        feature: "ANALYTICS",
        cfg: "nshfb_analytics",
        archive: "NshFirebaseAnalytics",
        on_macos: true,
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
        on_macos: true,
        modules: &[
            "AppCheckCore",
            "AppCheckRecaptchaProvider",
            "FirebaseAppCheck",
        ],
        frameworks: &["DeviceCheck"],
    },
    Product {
        feature: "APP_DISTRIBUTION",
        cfg: "nshfb_app_distribution",
        archive: "NshFirebaseAppDistribution",
        on_macos: false,
        modules: &["FirebaseAppDistribution", "FirebaseAppDistributionTarget"],
        frameworks: &["AuthenticationServices", "SafariServices"],
    },
    Product {
        feature: "AUTH_UI",
        cfg: "nshfb_auth_ui",
        archive: "NshFirebaseAuthUi",
        on_macos: true,
        modules: &[],
        frameworks: &["AuthenticationServices", "GameKit"],
    },
    Product {
        feature: "CRASHLYTICS",
        cfg: "nshfb_crashlytics",
        archive: "NshFirebaseCrashlytics",
        on_macos: true,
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
        on_macos: false,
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
        on_macos: true,
        modules: &["FirebaseMessaging"],
        frameworks: &[],
    },
    Product {
        feature: "PERF",
        cfg: "nshfb_perf",
        archive: "NshFirebasePerf",
        on_macos: false,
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
        on_macos: false,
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
        on_macos: true,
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
    fn is_wanted(&self, platform: Platform) -> bool {
        has_feature(self.feature) && (platform == Platform::Ios || self.on_macos)
    }

    fn owns(&self, module: &str) -> bool {
        self.archive == module || self.modules.contains(&module)
    }
}

const IOS_FRAMEWORKS: &[&str] = &[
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

const MACOS_FRAMEWORKS: &[&str] = &[
    "AppKit",
    "CFNetwork",
    "Foundation",
    "IOKit",
    "Network",
    "Security",
    "StoreKit",
    "SystemConfiguration",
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
    println!("cargo:rerun-if-changed=apple.lock.json");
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
    let platform = match variable("CARGO_CFG_TARGET_OS").as_str() {
        "ios" if variable("CARGO_CFG_TARGET_ABI") != "macabi" => Platform::Ios,
        "macos" => Platform::Macos,
        _ => return,
    };
    let target = variable("TARGET");
    let archives = archives_dir().map(|root| root.join(&target));
    if let Some(dir) = &archives {
        println!("cargo:rerun-if-changed={}", dir.display());
    }
    match archives.filter(|dir| dir.join("libNshFirebaseBridge.a").is_file()) {
        Some(dir) => link(&dir, &target, platform),
        None => missing(&target, platform),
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

fn is_published(target: &str) -> bool {
    let lock = Path::new(&variable("CARGO_MANIFEST_DIR")).join("apple.lock.json");
    fs::read_to_string(lock)
        .expect("read apple.lock.json")
        .contains(&format!("\"{target}\":"))
}

fn missing(target: &str, platform: Platform) {
    let published = is_published(target);
    let fetch = if published {
        format!("run nsh-firebase setup --target {target}")
    } else {
        format!(
            "none are published, so run nsh-firebase setup --target {target} --build-apple in a checkout of nsh-firebase"
        )
    };
    let message = format!(
        "no Firebase archives for {target}: {fetch}, or set NSH_FIREBASE_APPLE_DIR (NSH_FIREBASE_REQUIRE_NATIVE=0 builds without them, 1 refuses to)"
    );
    let required = match variable("NSH_FIREBASE_REQUIRE_NATIVE").as_str() {
        "1" => true,
        "0" => false,
        _ => {
            published
                && variable("PROFILE") == "release"
                && PRODUCTS.iter().any(|product| product.is_wanted(platform))
        }
    };
    if required && may_ship(target) {
        println!("cargo::error={message}");
    } else {
        println!("cargo:warning={message}");
    }
}

// why: whatever the target, nsh first describes native modules with an unoptimised build for this machine that never ships.
fn may_ship(target: &str) -> bool {
    target != variable("HOST") || variable("OPT_LEVEL") != "0"
}

fn is_left_out(module: &str, platform: Platform) -> bool {
    let mut owners = PRODUCTS
        .iter()
        .filter(|product| product.owns(module))
        .peekable();
    owners.peek().is_some() && !owners.any(|product| product.is_wanted(platform))
}

fn link(dir: &Path, target: &str, platform: Platform) {
    println!("cargo:rustc-cfg=nshfb_apple");
    println!("cargo:rustc-link-search=native={}", dir.display());
    let modules = modules_in(dir);
    for module in modules
        .iter()
        .filter(|module| !is_left_out(module, platform))
    {
        println!("cargo:rustc-link-lib=static:+whole-archive,-bundle={module}");
    }
    for product in PRODUCTS
        .iter()
        .filter(|product| product.is_wanted(platform))
    {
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
    let frameworks = match platform {
        Platform::Ios => IOS_FRAMEWORKS,
        Platform::Macos => MACOS_FRAMEWORKS,
    };
    for framework in frameworks {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    for library in ["c++", "sqlite3", "z"] {
        println!("cargo:rustc-link-lib={library}");
    }
    let (sdk_name, compiler_runtime) = match platform {
        Platform::Macos => ("macosx", "clang_rt.osx"),
        Platform::Ios if target == "aarch64-apple-ios" => ("iphoneos", "clang_rt.ios"),
        Platform::Ios => ("iphonesimulator", "clang_rt.iossim"),
    };
    let sdk = run(&["--sdk", sdk_name, "--show-sdk-path"]);
    println!("cargo:rustc-link-search=native={sdk}/usr/lib/swift");
    let swiftc = PathBuf::from(run(&["--sdk", sdk_name, "--find", "swiftc"]));
    if let Some(toolchain) = swiftc.parent().and_then(Path::parent) {
        println!(
            "cargo:rustc-link-search=native={}",
            toolchain.join("lib/swift").join(sdk_name).display()
        );
    }
    let resources = run(&["--sdk", sdk_name, "clang", "--print-resource-dir"]);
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
