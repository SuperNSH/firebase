use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};

use crate::features::{self, NATIVE};

pub(crate) struct App {
    pub(crate) dir: PathBuf,
    pub(crate) config: Value,
}

impl App {
    pub(crate) fn open(dir: &Path) -> Result<Self> {
        let path = dir.join("nsh.json");
        let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        let config: Value = serde_json::from_str(&text)
            .with_context(|| format!("{} is not JSON", path.display()))?;
        if !config.is_object() {
            bail!("{} is not an object", path.display());
        }
        Ok(Self {
            dir: dir.to_owned(),
            config,
        })
    }

    pub(crate) fn save(&self) -> Result<()> {
        let path = self.dir.join("nsh.json");
        let saved: Option<Value> = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok());
        if saved.as_ref() == Some(&self.config) {
            return Ok(());
        }
        let text = serde_json::to_string_pretty(&self.config)? + "\n";
        fs::write(&path, text).with_context(|| format!("write {}", path.display()))
    }

    pub(crate) fn object(&mut self, path: &[&str]) -> Result<&mut Map<String, Value>> {
        let mut at = &mut self.config;
        for key in path {
            let object = at
                .as_object_mut()
                .with_context(|| format!("nsh.json `{}` is not an object", path.join(".")))?;
            at = object
                .entry(*key)
                .or_insert_with(|| Value::Object(Map::new()));
        }
        at.as_object_mut()
            .with_context(|| format!("nsh.json `{}` is not an object", path.join(".")))
    }

    pub(crate) fn depends_on_native(&self) -> Result<bool> {
        Ok(self.dependency().is_some() || self.cargo_dependency()?.is_some())
    }

    pub(crate) fn native_dir(&self) -> Result<Option<PathBuf>> {
        if let Some(path) = self
            .dependency()
            .and_then(|dependency| dependency["path"].as_str())
        {
            return Ok(Some(self.dir.join(path)));
        }
        if self.cargo_dependency()?.is_none() {
            return Ok(None);
        }
        let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let output = Command::new(cargo)
            .args(["metadata", "--format-version", "1", "--manifest-path"])
            .arg(self.dir.join("Cargo.toml"))
            .output()
            .context("run cargo metadata")?;
        if !output.status.success() {
            bail!(
                "cargo metadata failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        let metadata: Value =
            serde_json::from_slice(&output.stdout).context("read what cargo metadata printed")?;
        let manifest = metadata["packages"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|package| package["name"] == NATIVE)
            .and_then(|package| package["manifest_path"].as_str());
        Ok(manifest
            .and_then(|manifest| Path::new(manifest).parent())
            .map(Path::to_owned))
    }

    pub(crate) fn features(&self, extra: &[String]) -> Result<Vec<String>> {
        let mut names: BTreeSet<String> = extra.iter().cloned().collect();
        let mut with_defaults = true;
        if let Some(dependency) = self.cargo_dependency()? {
            let listed = dependency.get("features").and_then(toml::Value::as_array);
            let listed = listed.into_iter().flatten();
            names.extend(listed.filter_map(|name| name.as_str().map(str::to_owned)));
            with_defaults = dependency
                .get("default-features")
                .and_then(toml::Value::as_bool)
                .unwrap_or(true);
        }
        if let Some(dependency) = self.dependency() {
            let listed = dependency["features"].as_array().into_iter().flatten();
            names.extend(listed.filter_map(|name| name.as_str().map(str::to_owned)));
            with_defaults = true;
        }
        if with_defaults {
            names.extend(features::DEFAULT.iter().map(|name| (*name).to_owned()));
        }
        features::validate(&names)?;
        Ok(names.into_iter().collect())
    }

    fn dependency(&self) -> Option<&Value> {
        self.config.get("dependencies")?.get(NATIVE)
    }

    fn cargo_dependency(&self) -> Result<Option<toml::Value>> {
        let path = self.dir.join("Cargo.toml");
        let Ok(text) = fs::read_to_string(&path) else {
            return Ok(None);
        };
        let manifest: toml::Value =
            toml::from_str(&text).with_context(|| format!("{} is not TOML", path.display()))?;
        let dependency = manifest
            .get("dependencies")
            .and_then(|dependencies| dependencies.get(NATIVE));
        Ok(dependency.cloned())
    }

    pub(crate) fn android_package(&self) -> Option<String> {
        let id = self.config["android"]["package"]
            .as_str()
            .or_else(|| self.config["id"].as_str())?;
        Some(
            id.split('.')
                .map(|part| {
                    let part = part.replace('-', "_");
                    if part.starts_with(|first: char| first.is_ascii_digit()) {
                        format!("a{part}")
                    } else {
                        part
                    }
                })
                .collect::<Vec<_>>()
                .join("."),
        )
    }

    pub(crate) fn apple_bundle(&self) -> Option<&str> {
        self.config["id"].as_str()
    }

    pub(crate) fn claims(&self, scheme: &str) -> bool {
        let schemes = self.config["schemes"].as_array().into_iter().flatten();
        schemes
            .filter_map(Value::as_str)
            .any(|claimed| claimed.eq_ignore_ascii_case(scheme))
    }

    pub(crate) fn claim(&mut self, scheme: &str) -> Result<()> {
        if self.claims(scheme) {
            return Ok(());
        }
        let schemes = self
            .object(&[])?
            .entry("schemes")
            .or_insert_with(|| Value::Array(Vec::new()));
        schemes
            .as_array_mut()
            .context("nsh.json `schemes` is not a list")?
            .push(scheme.into());
        Ok(())
    }
}
