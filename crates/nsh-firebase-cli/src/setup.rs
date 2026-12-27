use std::{collections::BTreeMap, path::PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::{
    android,
    app::App,
    apple, config,
    features::{self, NATIVE},
    flags::{self, Flags},
    web,
};

#[derive(clap::Args)]
pub(crate) struct Arguments {
    #[arg(help = "The directory that holds nsh.json")]
    #[arg(long, default_value = ".")]
    app: PathBuf,
    #[arg(help = "The Android config file [default: google-services.json of the app, if any]")]
    #[arg(long)]
    google_services: Option<PathBuf>,
    #[arg(help = "The Apple config file [default: GoogleService-Info.plist of the app, if any]")]
    #[arg(long)]
    plist: Option<PathBuf>,
    #[arg(help = "The build-time flags [default: firebase.json of the app, if any]")]
    #[arg(long)]
    firebase_json: Option<PathBuf>,
    #[arg(help = "A feature to set up besides the ones nsh.json or Cargo.toml lists")]
    #[arg(long = "feature")]
    features: Vec<String>,
    #[arg(help = "The page host to copy into the app, for the web")]
    #[arg(long)]
    web_host: Option<PathBuf>,
    #[arg(help = "Write the settings and download nothing")]
    #[arg(long)]
    offline: bool,
    #[arg(help = "A Maven repository to use instead of Google's and Maven Central")]
    #[arg(long = "repository")]
    repositories: Vec<String>,
    #[arg(help = "An Apple target to fetch archives for [default on macOS: every one]")]
    #[arg(long = "target")]
    targets: Vec<String>,
    #[arg(help = "Build the Apple archives from source, in a checkout of nsh-firebase")]
    #[arg(long)]
    build_apple: bool,
}

pub(crate) fn run(arguments: &Arguments) -> Result<()> {
    let mut app = App::open(&arguments.app)?;
    if !app.depends_on_native()? {
        eprintln!("warning: the app does not depend on {NATIVE}");
    }
    let features = app.features(&arguments.features)?;
    let beside = |name: &str| Some(arguments.app.join(name)).filter(|path| path.is_file());
    let google_services = arguments
        .google_services
        .clone()
        .or_else(|| beside("google-services.json"));
    let plist = arguments
        .plist
        .clone()
        .or_else(|| beside("GoogleService-Info.plist"));
    let flags = match arguments
        .firebase_json
        .clone()
        .or_else(|| beside("firebase.json"))
    {
        Some(path) => flags::read(&path)?,
        None => Flags::default(),
    };
    for warning in &flags.warnings {
        eprintln!("warning: {warning}");
    }
    let resources = match &google_services {
        Some(path) => Some(config::google_services(
            path,
            app.android_package().as_deref(),
        )?),
        None => None,
    };
    let options = match &plist {
        Some(path) => Some(config::google_service_info(path, app.apple_bundle())?),
        None => None,
    };
    if resources.is_none() && options.is_none() {
        eprintln!("warning: no google-services.json and no GoogleService-Info.plist");
    }
    claim_sign_in_schemes(&mut app, resources.as_ref(), options.as_ref(), &features)?;
    write_entitlements(&mut app, &features, &flags)?;
    write_apple(&mut app, options, &flags)?;
    write_android(&mut app, &flags)?;
    if let Some(source) = &arguments.web_host {
        web::install(&mut app, source)?;
    }
    app.save()?;
    if let Some(resources) = &resources {
        android::write_config(&app.dir, resources)?;
    }
    android::write_flags(&app.dir, &flags.android)?;
    println!("Wrote the settings of {}", app.dir.display());
    if arguments.offline {
        return Ok(());
    }
    let libraries = features::libraries(&features, !flags.no_crashlytics_ndk);
    android::vendor(&app.dir, &libraries, &arguments.repositories)?;
    fetch_apple(&app, arguments)
}

fn claim_sign_in_schemes(
    app: &mut App,
    resources: Option<&BTreeMap<String, String>>,
    options: Option<&Value>,
    features: &[String],
) -> Result<()> {
    let listed = |feature: &str| features.iter().any(|name| name == feature);
    let apple = options.and_then(|options| options["appId"].as_str());
    let android = resources.and_then(|resources| resources.get("google_app_id"));
    if let Some(app_id) = apple
        && (listed("phone-auth") || listed("auth-session"))
    {
        app.claim(&config::app_id_scheme(app_id))?;
    }
    if let Some(app_id) = android
        && listed("auth-session")
    {
        app.claim(&config::app_id_scheme(app_id))?;
    }
    Ok(())
}

fn write_entitlements(app: &mut App, features: &[String], flags: &Flags) -> Result<()> {
    if !features.iter().any(|name| name == "auth-ui") {
        return Ok(());
    }
    for platform in ["ios", "macos"] {
        let apple_sign_in = platform == "ios" || flags.macos_apple_sign_in;
        if !apple_sign_in && !flags.game_center {
            continue;
        }
        let entitlements = app.object(&[platform, "entitlements"])?;
        if apple_sign_in {
            entitlements.insert(config::APPLE_SIGN_IN.to_owned(), json!(["Default"]));
        }
        if flags.game_center {
            entitlements.insert(config::GAME_CENTER.to_owned(), Value::Bool(true));
        }
    }
    if flags.macos_apple_sign_in {
        println!(
            "macOS: added {}; the app launches only when signed with a provisioning profile that allows Sign in with Apple",
            config::APPLE_SIGN_IN
        );
    }
    Ok(())
}

fn write_apple(app: &mut App, options: Option<Value>, flags: &Flags) -> Result<()> {
    for platform in ["ios", "macos"] {
        let listed = app.config[platform].get("infoPlist").is_some();
        if options.is_none() && flags.apple.is_empty() && !listed {
            continue;
        }
        let plist = app.object(&[platform, "infoPlist"])?;
        plist.retain(|key, _| !flags::is_apple_key(key));
        for (key, value) in &flags.apple {
            plist.insert(key.clone(), value.clone());
        }
        if let Some(options) = &options {
            plist.insert("NSHFirebaseOptions".to_owned(), options.clone());
        }
    }
    Ok(())
}

fn write_android(app: &mut App, flags: &Flags) -> Result<()> {
    if flags.metadata.is_empty() && app.config["android"].get("application").is_none() {
        return Ok(());
    }
    let entries = app
        .object(&["android"])?
        .entry("application")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .context("nsh.json `android.application` is not a list")?;
    entries.retain(|entry| !entry.as_str().is_some_and(flags::is_metadata));
    entries.extend(flags.metadata.iter().map(|entry| entry.as_str().into()));
    Ok(())
}

fn fetch_apple(app: &App, arguments: &Arguments) -> Result<()> {
    for target in &arguments.targets {
        if !apple::TRIPLES.contains(&target.as_str()) {
            bail!("Firebase has no archives for {target}");
        }
    }
    let targets: Vec<&str> = if !arguments.targets.is_empty() {
        arguments.targets.iter().map(String::as_str).collect()
    } else if cfg!(target_os = "macos") {
        apple::TRIPLES.to_vec()
    } else {
        Vec::new()
    };
    if targets.is_empty() {
        return Ok(());
    }
    let lock = apple::lock()?;
    let root = apple::archives()?;
    let native = match arguments.build_apple {
        true => Some(app.native_dir()?.with_context(|| {
            format!("--build-apple needs a checkout of nsh-firebase: the app has no {NATIVE}")
        })?),
        false => None,
    };
    for triple in targets {
        if let Some(native) = &native {
            apple::build(native, triple)?;
        } else if !apple::fetch(&lock, &root, triple)? {
            eprintln!(
                "warning: no Firebase archives for {triple} are published; \
                 in a checkout of nsh-firebase, add --build-apple"
            );
        }
    }
    Ok(())
}
