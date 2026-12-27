use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, Result};
use nsh_native_deps::maven::{self, Coordinate, Repositories, Target};

use crate::{features, flags::Resource, kotlin};

const CONFIG: &str = "android/res/values/nsh_firebase.xml";
const FLAGS: &str = "android/res/values/nsh_firebase_flags.xml";
pub(crate) const BRIDGE: &str = "android/nsh-firebase-bridge.aar";

pub(crate) fn config_file(app: &Path) -> PathBuf {
    app.join(CONFIG)
}

pub(crate) fn app_id(app: &Path) -> Option<String> {
    let text = fs::read_to_string(config_file(app)).ok()?;
    let value = text.split(r#"name="google_app_id""#).nth(1)?;
    let value = value.split_once('>')?.1.split_once('<')?.0;
    Some(value.to_owned())
}

pub(crate) fn write_config(app: &Path, values: &BTreeMap<String, String>) -> Result<()> {
    let lines = values.iter().map(|(name, value)| {
        format!(
            r#"<string name="{name}" translatable="false">{}</string>"#,
            escaped(value)
        )
    });
    write_resources(&config_file(app), lines)
}

pub(crate) fn write_flags(app: &Path, flags: &[Resource]) -> Result<()> {
    let path = app.join(FLAGS);
    if flags.is_empty() {
        let _ = fs::remove_file(path);
        return Ok(());
    }
    let lines = flags.iter().map(|flag| {
        let Resource { kind, name, value } = flag;
        format!(r#"<{kind} name="{name}">{}</{kind}>"#, escaped(value))
    });
    write_resources(&path, lines)
}

fn write_resources(path: &Path, lines: impl Iterator<Item = String>) -> Result<()> {
    let mut text = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n");
    for line in lines {
        text += &format!("    {line}\n");
    }
    text += "</resources>\n";
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    }
    fs::write(path, text).with_context(|| format!("write {}", path.display()))
}

fn escaped(value: &str) -> String {
    let mut text = String::new();
    for c in value.chars() {
        match c {
            '&' => text += "&amp;",
            '<' => text += "&lt;",
            '>' => text += "&gt;",
            '\'' | '"' | '\\' => {
                text.push('\\');
                text.push(c);
            }
            c => text.push(c),
        }
    }
    if text.starts_with('?') {
        text.insert(0, '\\');
    }
    text
}

pub(crate) struct Vendored {
    target: Target,
    record: maven::Record,
}

impl Vendored {
    pub(crate) fn of(app: &Path) -> Result<Self> {
        let target = Target::find(app, false)?;
        let record = target.record()?;
        Ok(Self { target, record })
    }

    pub(crate) fn missing(&self, wanted: &[&str]) -> Vec<String> {
        let lost = |library: &str| {
            let module = features::module(library);
            !self.record.libraries.iter().any(|one| one == library)
                || !self
                    .record
                    .resolved
                    .iter()
                    .any(|file| features::module(&file.library) == module)
                || self.record.resolved.iter().any(|file| {
                    features::module(&file.library) == module
                        && !self.target.dir().join(&file.path).is_file()
                })
        };
        wanted
            .iter()
            .filter(|library| lost(library))
            .map(|library| (*library).to_owned())
            .collect()
    }

    fn strip_kotlin_modules(&self) -> Result<()> {
        self.record
            .resolved
            .iter()
            .map(|file| self.target.dir().join(&file.path))
            .filter(|path| path.is_file())
            .try_for_each(|path| kotlin::strip_modules(&path))
    }

    fn unwanted(&self, wanted: &[&str]) -> bool {
        self.record
            .libraries
            .iter()
            .any(|library| features::is_managed(library) && !wanted.contains(&library.as_str()))
    }
}

pub(crate) fn vendor(app: &Path, wanted: &[&str], repositories: &[String]) -> Result<()> {
    let vendored = Vendored::of(app)?;
    if vendored.missing(wanted).is_empty() && !vendored.unwanted(wanted) {
        vendored.strip_kotlin_modules()?;
        println!("The Android libraries are up to date");
        return Ok(());
    }
    let record = &vendored.record;
    let own = record
        .libraries
        .iter()
        .map(String::as_str)
        .filter(|library| !features::is_managed(library));
    let coordinates: Vec<Coordinate> = own
        .chain(wanted.iter().copied())
        .map(Coordinate::from_str)
        .collect::<Result<_>>()?;
    let mut recorded = record.repositories.clone();
    if !repositories.is_empty() {
        recorded = repositories.to_vec();
    }
    let urls = if recorded.is_empty() {
        maven::repositories_of(record)
    } else {
        recorded.clone()
    };
    let mut source = Repositories::new(&urls)?;
    let summary = maven::vendor(&vendored.target, &mut source, &coordinates, recorded)
        .context("vendor the Android libraries")?;
    Vendored::of(app)?.strip_kotlin_modules()?;
    for warning in &summary.warnings {
        eprintln!("warning: {warning}");
    }
    println!(
        "Vendored {} Android files of {} libraries",
        summary.files,
        summary.modules.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resource_value_is_escaped() {
        assert_eq!(escaped(r#"a&b<c>"d'\"#), r#"a&amp;b&lt;c&gt;\"d\'\\"#);
        assert_eq!(escaped("?x"), "\\?x");
    }
}
