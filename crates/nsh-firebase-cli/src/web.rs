use std::{fs, path::Path};

use anyhow::{Context, Result};
use serde_json::Value;

use crate::app::App;

const HOST: &str = "nsh-firebase-host.js";
const CONNECT: &[&str] = &[
    "*.googleapis.com",
    "www.google.com",
    "www.google-analytics.com",
    "*.google-analytics.com",
    "www.googletagmanager.com",
    "www.gstatic.com",
];

pub(crate) fn install(app: &mut App, source: &Path) -> Result<()> {
    let target = app.dir.join(HOST);
    let script = fs::read(source).with_context(|| format!("read {}", source.display()))?;
    fs::write(&target, script).with_context(|| format!("write {}", target.display()))?;
    let web = app.object(&["web"])?;
    web.insert("host".to_owned(), format!("./{HOST}").into());
    let connect = web
        .entry("connect")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .context("nsh.json `web.connect` is not a list")?;
    for host in CONNECT {
        if !connect.iter().any(|listed| listed == host) {
            connect.push((*host).into());
        }
    }
    Ok(())
}
