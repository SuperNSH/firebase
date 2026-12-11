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
    flags,
};

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Platform {
    Android,
    Ios,
}

#[derive(clap::Args)]
pub(crate) struct Arguments {
    #[arg(help = "The directory that holds nsh.json")]
    #[arg(long, default_value = ".")]
    app: PathBuf,
    #[arg(help = "The platforms to check [default: every one]")]
    #[arg(long = "platform")]
    platforms: Vec<Platform>,
    #[arg(help = "The Apple target the archives are for")]
    #[arg(long = "target", default_values = apple::TRIPLES)]
    targets: Vec<String>,
}

pub(crate) fn run(arguments: &Arguments) -> Result<()> {
    let app = App::open(&arguments.app)?;
    let mut problems = Vec::new();
    if !app.depends_on_native()? {
        problems.push(format!("the app does not depend on {NATIVE}"));
    }
    let features = app.features(&[])?;
    let checks =
        |platform| arguments.platforms.is_empty() || arguments.platforms.contains(&platform);
    if checks(Platform::Android) {
        check_android(&app, &features, &mut problems)?;
    }
    if checks(Platform::Ios) {
        check_ios(&app, &features, &arguments.targets, &mut problems)?;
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

fn check_android(app: &App, features: &[String], problems: &mut Vec<String>) -> Result<()> {
    if !android::config_file(&app.dir).is_file() {
        problems.push("Android has no nsh_firebase.xml: give setup a google-services.json".into());
    }
    let flags = app.dir.join("firebase.json");
    let ndk = !flags.is_file() || !flags::read(&flags)?.no_crashlytics_ndk;
    let libraries = features::libraries(features, ndk);
    for library in Vendored::of(&app.dir)?.missing(&libraries) {
        problems.push(format!("Android has no {library}"));
    }
    Ok(())
}

fn check_ios(
    app: &App,
    features: &[String],
    targets: &[String],
    problems: &mut Vec<String>,
) -> Result<()> {
    let options = &app.config["ios"]["infoPlist"]["NSHFirebaseOptions"];
    match options["appId"].as_str() {
        None => problems
            .push("iOS has no NSHFirebaseOptions: give setup a GoogleService-Info.plist".into()),
        Some(app_id) => {
            let scheme = config::phone_auth_scheme(app_id);
            if features.iter().any(|name| name == "phone-auth") && !app.claims(&scheme) {
                problems.push(format!(
                    "phone sign-in needs the scheme {scheme} in nsh.json `schemes`"
                ));
            }
        }
    }
    let Ok(root) = apple::archives() else {
        problems.push("iOS has no Firebase archives: set NSH_FIREBASE_APPLE_DIR".into());
        return Ok(());
    };
    for triple in targets {
        if !apple::is_present(&root, triple) {
            problems.push(format!("iOS has no Firebase archives for {triple}"));
        }
    }
    Ok(())
}

fn check_session(app: &App, features: &[String], problems: &mut Vec<String>) {
    let schemes = app.config["schemes"].as_array().map_or(0, Vec::len);
    if features.iter().any(|name| name == "auth-session") && schemes == 0 {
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
