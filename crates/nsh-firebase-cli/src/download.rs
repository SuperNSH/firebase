use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

pub(crate) fn verified(url: &str, sha256: &str) -> Result<NamedTempFile> {
    let mut file = NamedTempFile::new().context("create a temporary file")?;
    let mut reader = open(url)?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        let read = reader
            .read(&mut buffer)
            .with_context(|| format!("read {url}"))?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
        file.write_all(&buffer[..read])
            .context("write a temporary file")?;
    }
    file.flush().context("write a temporary file")?;
    let found: String = digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if found != sha256.to_ascii_lowercase() {
        bail!("{url}: its SHA-256 is {found}, and {sha256} was expected");
    }
    Ok(file)
}

fn open(url: &str) -> Result<Box<dyn Read>> {
    if let Some(path) = url.strip_prefix("file://") {
        let path = Path::new(path);
        let file = fs::File::open(path).with_context(|| format!("read {}", path.display()))?;
        return Ok(Box::new(file));
    }
    if !url.starts_with("https://") {
        bail!("{url} is not an https:// or file:// URL");
    }
    let response = ureq::get(url)
        .call()
        .with_context(|| format!("download {url}"))?;
    Ok(Box::new(response.into_body().into_reader()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn url_of(path: &Path) -> String {
        format!("file://{}", path.display())
    }

    pub(crate) fn sha256_of(path: &Path) -> String {
        Sha256::digest(fs::read(path).unwrap())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    #[test]
    fn a_download_with_the_wrong_checksum_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        fs::write(&path, "bytes").unwrap();
        let url = url_of(&path);
        assert!(verified(&url, &sha256_of(&path)).is_ok());
        let error = verified(&url, &"0".repeat(64)).unwrap_err();
        assert!(error.to_string().contains("SHA-256"), "{error}");
    }

    #[test]
    fn a_plain_http_download_is_refused() {
        let error = verified("http://example.com/a.zip", "").unwrap_err();
        assert!(error.to_string().contains("https://"), "{error}");
    }
}
