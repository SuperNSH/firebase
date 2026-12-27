use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};
use clap::ValueEnum;
use serde_json::Value;

use crate::{
    android::{self, Vendored},
    app::App,
    apple, config,
    features::{self, NATIVE},
    flags::{self, Flags},
};

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Platform {
    Android,
    Ios,
    Macos,
}

#[derive(clap::Args)]
pub(crate) struct Arguments {
    #[arg(help = "The directory that holds nsh.json")]
    #[arg(long, default_value = ".")]
    app: PathBuf,
    #[arg(help = "The platforms to check [default: android and ios]")]
    #[arg(long = "platform")]
    platforms: Vec<Platform>,
    #[arg(help = "The Apple target the archives are for")]
    #[arg(long = "target")]
    targets: Vec<String>,
}

pub(crate) fn run(arguments: &Arguments) -> Result<()> {
    let app = App::open(&arguments.app)?;
    let mut problems = Vec::new();
    if !app.depends_on_native()? {
        problems.push(format!("the app does not depend on {NATIVE}"));
    }
    let features = app.features(&[])?;
    let flags = app.dir.join("firebase.json");
    let flags = if flags.is_file() {
        flags::read(&flags)?
    } else {
        Flags::default()
    };
    let checks = |platform: Platform| {
        if arguments.platforms.is_empty() {
            platform != Platform::Macos
        } else {
            arguments.platforms.contains(&platform)
        }
    };
    if checks(Platform::Android) {
        check_android(&app, &features, &flags, &mut problems)?;
    }
    if checks(Platform::Ios) {
        check_ios(&app, &features, &flags, &arguments.targets, &mut problems);
    }
    if checks(Platform::Macos) {
        check_macos(&app, &features, &flags, &arguments.targets, &mut problems);
    }
    check_session(&app, &features, &mut problems);
    check_grants(&app, &mut problems);
    if problems.is_empty() {
        println!("Firebase is set up");
        return Ok(());
    }
    for problem in &problems {
        println!("- {problem}");
    }
    bail!("{} problems; nsh-firebase setup fixes most", problems.len())
}

fn check_android(
    app: &App,
    features: &[String],
    flags: &Flags,
    problems: &mut Vec<String>,
) -> Result<()> {
    if !android::config_file(&app.dir).is_file() {
        problems.push("Android has no nsh_firebase.xml: give setup a google-services.json".into());
    }
    let libraries = features::libraries(features, !flags.no_crashlytics_ndk);
    for library in Vendored::of(&app.dir)?.missing(&libraries) {
        problems.push(format!("Android has no {library}"));
    }
    if let Some(app_id) = android::app_id(&app.dir)
        && features.iter().any(|name| name == "auth-session")
    {
        check_scheme(app, &app_id, "Android provider sign-in", problems);
    }
    match app.native_dir() {
        Ok(Some(native)) if !native.join(android::BRIDGE).is_file() => problems.push(format!(
            "Android has no {}: build it with scripts/native/build-aar.sh",
            native.join(android::BRIDGE).display()
        )),
        Ok(_) => {}
        Err(error) => problems.push(format!("Android bridge not checked: {error:#}")),
    }
    Ok(())
}

fn check_ios(
    app: &App,
    features: &[String],
    flags: &Flags,
    targets: &[String],
    problems: &mut Vec<String>,
) {
    match app_id(app, "ios") {
        None => problems
            .push("iOS has no NSHFirebaseOptions: give setup a GoogleService-Info.plist".into()),
        Some(app_id) => {
            if features.iter().any(|name| name == "phone-auth") {
                check_scheme(app, app_id, "phone sign-in", problems);
            }
        }
    }
    check_entitlements(app, "ios", features, flags, problems);
    let triples = chosen(
        targets,
        "-apple-ios",
        &["aarch64-apple-ios", "aarch64-apple-ios-sim"],
    );
    check_archives("iOS", &triples, problems);
}

fn check_macos(
    app: &App,
    features: &[String],
    flags: &Flags,
    targets: &[String],
    problems: &mut Vec<String>,
) {
    match app_id(app, "macos") {
        None => problems
            .push("macOS has no NSHFirebaseOptions: give setup a GoogleService-Info.plist".into()),
        Some(app_id) => {
            if features.iter().any(|name| name == "auth-session") {
                check_scheme(app, app_id, "macOS provider sign-in", problems);
            }
        }
    }
    check_entitlements(app, "macos", features, flags, problems);
    if features.iter().any(|name| name == "auth-ui") && !flags.macos_apple_sign_in {
        println!(
            "warning: macOS: Sign in with Apple fails without \"macos_apple_sign_in\": true in firebase.json"
        );
    }
    let triples = chosen(targets, "-apple-darwin", &["aarch64-apple-darwin"]);
    check_archives("macOS", &triples, problems);
}

fn app_id<'a>(app: &'a App, platform: &str) -> Option<&'a str> {
    app.config[platform]["infoPlist"]["NSHFirebaseOptions"]["appId"].as_str()
}

fn check_scheme(app: &App, app_id: &str, what: &str, problems: &mut Vec<String>) {
    let scheme = config::app_id_scheme(app_id);
    if !app.claims(&scheme) {
        problems.push(format!(
            "{what} needs the scheme {scheme} in nsh.json `schemes`"
        ));
    }
}

fn check_entitlements(
    app: &App,
    platform: &str,
    features: &[String],
    flags: &Flags,
    problems: &mut Vec<String>,
) {
    if !features.iter().any(|name| name == "auth-ui") {
        return;
    }
    let apple_sign_in =
        (platform == "ios" || flags.macos_apple_sign_in).then_some(config::APPLE_SIGN_IN);
    let game_center = flags.game_center.then_some(config::GAME_CENTER);
    for entitlement in apple_sign_in.into_iter().chain(game_center) {
        if app.config[platform]["entitlements"]
            .get(entitlement)
            .is_none()
        {
            problems.push(format!(
                "{platform} needs the entitlement {entitlement} in nsh.json `{platform}.entitlements`"
            ));
        }
    }
}

fn chosen<'a>(targets: &'a [String], family: &str, every: &[&'a str]) -> Vec<&'a str> {
    let listed: Vec<&str> = targets
        .iter()
        .map(String::as_str)
        .filter(|target| target.contains(family))
        .collect();
    if listed.is_empty() {
        every.to_vec()
    } else {
        listed
    }
}

fn check_archives(name: &str, triples: &[&str], problems: &mut Vec<String>) {
    let Ok(root) = apple::archives() else {
        problems.push(format!(
            "{name} has no Firebase archives: set NSH_FIREBASE_APPLE_DIR"
        ));
        return;
    };
    for triple in triples {
        if !apple::is_present(&root, triple) {
            problems.push(format!("{name} has no Firebase archives for {triple}"));
        }
    }
}

fn check_session(app: &App, features: &[String], problems: &mut Vec<String>) {
    let schemes = app.config["schemes"].as_array().into_iter().flatten();
    let own = schemes
        .filter_map(Value::as_str)
        .any(|scheme| !scheme.starts_with(config::APP_ID_SCHEME_PREFIX));
    if features.iter().any(|name| name == "auth-session") && !own {
        problems.push("auth-session needs a scheme of the app's own in nsh.json `schemes`".into());
    }
}

const HOSTS: &[(&str, &[&str])] = &[
    ("ai", &["firebasevertexai.googleapis.com"]),
    ("analytics", &["www.google-analytics.com"]),
    ("app-check", &["firebaseappcheck.googleapis.com"]),
    (
        "auth",
        &[
            "identitytoolkit.googleapis.com",
            "securetoken.googleapis.com",
        ],
    ),
    ("data-connect", &["firebasedataconnect.googleapis.com"]),
    ("firestore", &["firestore.googleapis.com"]),
    ("installations", &["firebaseinstallations.googleapis.com"]),
    (
        "remote-config",
        &[
            "firebaseinstallations.googleapis.com",
            "firebaseremoteconfig.googleapis.com",
        ],
    ),
    ("storage", &["firebasestorage.googleapis.com"]),
];

fn check_grants(app: &App, problems: &mut Vec<String>) {
    let Some(capabilities) = app.config.get("capabilities") else {
        return;
    };
    let granted = granted_hosts(&capabilities["network"]);
    let mut sources = String::new();
    read_sources(&app.dir, &mut sources);
    for (product, hosts) in HOSTS {
        let imported = ['"', '\'']
            .iter()
            .any(|quote| sources.contains(&format!("nsh-firebase/{product}{quote}")));
        for host in hosts
            .iter()
            .filter(|host| imported && !allows(&granted, host))
        {
            problems.push(format!(
                "nsh-firebase/{product} needs {host} in nsh.json `capabilities.network.hosts`"
            ));
        }
    }
}

fn granted_hosts(network: &Value) -> Vec<&str> {
    let list = |key: &str| network[key].as_array().into_iter().flatten();
    list("hosts")
        .filter_map(Value::as_str)
        .chain(list("http").filter_map(|rule| rule["host"].as_str()))
        .collect()
}

fn allows(granted: &[&str], host: &str) -> bool {
    granted
        .iter()
        .any(|pattern| match pattern.strip_prefix('*') {
            Some(suffix) => host.ends_with(suffix),
            None => pattern.eq_ignore_ascii_case(host),
        })
}

fn read_sources(dir: &Path, sources: &mut String) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(".");
        let extension = path.extension().and_then(|extension| extension.to_str());
        if path.is_dir() {
            if !name.starts_with('.') && !matches!(name, "node_modules" | "target" | "android") {
                read_sources(&path, sources);
            }
        } else if matches!(extension, Some("js" | "jsx" | "ts" | "tsx"))
            && let Ok(text) = fs::read_to_string(&path)
        {
            *sources += &text;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_grants_its_hosts() {
        assert!(allows(&["*"], "firestore.googleapis.com"));
        assert!(allows(&["*.googleapis.com"], "firestore.googleapis.com"));
        assert!(!allows(&["googleapis.com"], "firestore.googleapis.com"));
        assert!(!allows(&[], "firestore.googleapis.com"));
    }
}
