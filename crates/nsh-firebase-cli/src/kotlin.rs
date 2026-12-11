use std::{
    fs,
    io::{Cursor, Read, Write},
    path::Path,
};

use anyhow::{Context, Result};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub(crate) fn strip_modules(path: &Path) -> Result<()> {
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let stripped = without_modules(&bytes).with_context(|| format!("strip {}", path.display()))?;
    if let Some(stripped) = stripped {
        fs::write(path, stripped).with_context(|| format!("write {}", path.display()))?;
    }
    Ok(())
}

// why: nsh package refuses two jars whose META-INF/*.kotlin_module differ, and Google's AARs bundle clashing copies.
fn is_module(name: &str) -> bool {
    name.starts_with("META-INF/") && name.ends_with(".kotlin_module")
}

fn without_modules(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    let Ok(mut archive) = ZipArchive::new(Cursor::new(bytes)) else {
        return Ok(None);
    };
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    let mut changed = false;
    for index in 0..archive.len() {
        let name = archive.by_index_raw(index)?.name()?.into_owned();
        if is_module(&name) {
            changed = true;
            continue;
        }
        if name.ends_with(".jar") {
            let mut jar = Vec::new();
            archive.by_index(index)?.read_to_end(&mut jar)?;
            if let Some(jar) = without_modules(&jar)? {
                out.start_file(name, SimpleFileOptions::default())?;
                out.write_all(&jar)?;
                changed = true;
                continue;
            }
        }
        out.raw_copy_file(archive.by_index_raw(index)?)?;
    }
    if !changed {
        return Ok(None);
    }
    Ok(Some(out.finish()?.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODULE: &str = "META-INF/shared.kotlin_module";

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn files_of(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
        (0..zip.len())
            .map(|index| {
                let mut entry = zip.by_index(index).unwrap();
                let name = entry.name().unwrap().into_owned();
                let mut contents = Vec::new();
                entry.read_to_end(&mut contents).unwrap();
                (name, contents)
            })
            .collect()
    }

    #[test]
    fn the_jars_of_a_library_lose_only_their_kotlin_modules() {
        let jar = zip_of(&[
            ("a/B.class", b"class"),
            (MODULE, b"metadata"),
            ("META-INF/services/a.B", b"a.C"),
        ]);
        let aar = zip_of(&[
            ("AndroidManifest.xml", b"<manifest/>"),
            ("classes.jar", &jar),
            ("libs/inner.jar", &jar),
        ]);
        let files = files_of(&without_modules(&aar).unwrap().unwrap());
        let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            ["AndroidManifest.xml", "classes.jar", "libs/inner.jar"]
        );
        assert_eq!(files[0].1, b"<manifest/>");
        for (_, jar) in &files[1..] {
            assert_eq!(
                files_of(jar),
                [
                    ("a/B.class".to_owned(), b"class".to_vec()),
                    ("META-INF/services/a.B".to_owned(), b"a.C".to_vec()),
                ]
            );
        }
    }

    #[test]
    fn a_plain_jar_loses_its_kotlin_modules() {
        let jar = zip_of(&[("a/B.class", b"class"), (MODULE, b"metadata")]);
        let stripped = without_modules(&jar).unwrap().unwrap();
        assert_eq!(
            files_of(&stripped),
            [("a/B.class".to_owned(), b"class".to_vec())]
        );
    }

    #[test]
    fn a_file_without_kotlin_modules_is_left_alone() {
        let jar = zip_of(&[("a/B.class", b"class")]);
        let aar = zip_of(&[("classes.jar", &jar)]);
        assert!(without_modules(&aar).unwrap().is_none());
        assert!(without_modules(b"not an archive").unwrap().is_none());
    }
}
