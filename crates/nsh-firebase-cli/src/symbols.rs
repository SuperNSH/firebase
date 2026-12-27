use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use clap::Subcommand;

use crate::download;

const TOOL_URL: &str =
    "https://raw.githubusercontent.com/firebase/firebase-ios-sdk/13.1.1/Crashlytics/upload-symbols";
const TOOL_SHA256: &str = "ad9cd5816b9abe1f746ff37b073d3b3cf3a2dc835f1a1476bc30ba5bf66e2822";

#[derive(clap::Args)]
pub(crate) struct Arguments {
    #[command(subcommand)]
    platform: Platform,
}

#[derive(Subcommand)]
enum Platform {
    #[command(about = "Uploads the native libraries of an Android package with the Firebase CLI")]
    Android {
        #[arg(help = "The Firebase app id, such as 1:123:android:abc")]
        #[arg(long)]
        app_id: String,
        #[arg(help = "The symbols directory nsh package wrote")]
        #[arg(long, default_value = "symbols")]
        symbols: PathBuf,
        #[arg(help = "Print the command and run nothing")]
        #[arg(long)]
        dry_run: bool,
    },
    #[command(about = "Uploads the debug symbols of an iOS package, on macOS")]
    Ios {
        #[arg(help = "The .app directory nsh package wrote")]
        #[arg(long)]
        app: PathBuf,
        #[arg(help = "The app's GoogleService-Info.plist")]
        #[arg(long)]
        plist: PathBuf,
        #[arg(help = "The Crashlytics upload-symbols tool [default: downloaded]")]
        #[arg(long)]
        tool: Option<PathBuf>,
        #[arg(help = "Print the commands and run nothing")]
        #[arg(long)]
        dry_run: bool,
    },
    #[command(about = "Uploads the debug symbols of a macOS package, on macOS")]
    Macos {
        #[arg(help = "The .app directory nsh package wrote")]
        #[arg(long)]
        app: PathBuf,
        #[arg(help = "The app's GoogleService-Info.plist")]
        #[arg(long)]
        plist: PathBuf,
        #[arg(help = "The Crashlytics upload-symbols tool [default: downloaded]")]
        #[arg(long)]
        tool: Option<PathBuf>,
        #[arg(help = "Print the commands and run nothing")]
        #[arg(long)]
        dry_run: bool,
    },
}

pub(crate) fn run(arguments: &Arguments) -> Result<()> {
    match &arguments.platform {
        Platform::Android {
            app_id,
            symbols,
            dry_run,
        } => android(app_id, symbols, *dry_run),
        Platform::Ios {
            app,
            plist,
            tool,
            dry_run,
        } => apple(app, &IOS, plist, tool.as_deref(), *dry_run),
        Platform::Macos {
            app,
            plist,
            tool,
            dry_run,
        } => apple(app, &MACOS, plist, tool.as_deref(), *dry_run),
    }
}

fn android(app_id: &str, symbols: &Path, dry_run: bool) -> Result<()> {
    if !app_id.contains(":android:") {
        bail!("{app_id} is not the id of an Android app");
    }
    if !symbols.is_dir() {
        bail!("{} is not a directory", symbols.display());
    }
    let mut command = Command::new("firebase");
    command
        .arg("crashlytics:symbols:upload")
        .arg(format!("--app={app_id}"))
        .arg(symbols);
    execute(&mut command, dry_run)
}

struct Bundle {
    info: &'static str,
    binaries: &'static str,
    platform: &'static str,
}

const IOS: Bundle = Bundle {
    info: "Info.plist",
    binaries: "",
    platform: "ios",
};

const MACOS: Bundle = Bundle {
    info: "Contents/Info.plist",
    binaries: "Contents/MacOS",
    platform: "mac",
};

fn apple(
    app: &Path,
    bundle: &Bundle,
    plist: &Path,
    tool: Option<&Path>,
    dry_run: bool,
) -> Result<()> {
    if !plist.is_file() {
        bail!("{} does not exist", plist.display());
    }
    let info = plist::Value::from_file(app.join(bundle.info))
        .with_context(|| format!("{} holds no Info.plist", app.display()))?;
    let name = info
        .as_dictionary()
        .and_then(|info| info.get("CFBundleExecutable")?.as_string())
        .context("Info.plist has no CFBundleExecutable")?;
    let work = tempfile::tempdir().context("create a temporary directory")?;
    let symbols = work.path().join(format!("{name}.app.dSYM"));
    execute(
        Command::new("dsymutil")
            .arg(app.join(bundle.binaries).join(name))
            .arg("-o")
            .arg(&symbols),
        dry_run,
    )?;
    let tool = match tool {
        Some(tool) => tool.to_owned(),
        None if dry_run => PathBuf::from("upload-symbols"),
        None => downloaded_tool(work.path())?,
    };
    execute(
        Command::new(tool)
            .arg("-gsp")
            .arg(plist)
            .args(["-p", bundle.platform])
            .arg(&symbols),
        dry_run,
    )
}

fn downloaded_tool(dir: &Path) -> Result<PathBuf> {
    let file = download::verified(TOOL_URL, TOOL_SHA256)?;
    let tool = dir.join("upload-symbols");
    fs::copy(file.path(), &tool).context("copy upload-symbols")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755))
            .context("make upload-symbols executable")?;
    }
    Ok(tool)
}

fn execute(command: &mut Command, dry_run: bool) -> Result<()> {
    if dry_run {
        let mut line = command.get_program().to_string_lossy().into_owned();
        for argument in command.get_args() {
            line += &format!(" {}", argument.to_string_lossy());
        }
        println!("{line}");
        return Ok(());
    }
    let name = command.get_program().to_string_lossy().into_owned();
    let status = command.status().with_context(|| format!("run {name}"))?;
    if !status.success() {
        bail!("{name} failed");
    }
    Ok(())
}
