use std::{
    collections::BTreeMap,
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::download;

const LOCK: &str = include_str!("../../nsh-firebase-native/apple.lock.json");
const VERSION: &str = include_str!("../../nsh-firebase-native/apple.version");
const BRIDGE: &str = "libNshFirebaseBridge.a";
const CPU_ARM64: u32 = 0x0100_000c;
const CPU_X86_64: u32 = 0x0100_0007;
const NOT_ON_MACOS: &str = "GoogleAdsOnDeviceConversion";
const FAT: u32 = 0xcafe_babe;

pub(crate) const TRIPLES: [&str; 4] = [
    "aarch64-apple-ios",
    "aarch64-apple-ios-sim",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
];

#[derive(Deserialize)]
pub(crate) struct Lock {
    archives: BTreeMap<String, Archive>,
    google: Vec<Google>,
}

#[derive(Deserialize)]
struct Archive {
    url: String,
    sha256: String,
}

#[derive(Deserialize)]
struct Google {
    name: String,
    url: String,
    sha256: String,
}

pub(crate) fn lock() -> Result<Lock> {
    serde_json::from_str(LOCK).context("apple.lock.json has another shape")
}

pub(crate) fn archives() -> Result<PathBuf> {
    if let Some(dir) = env::var_os("NSH_FIREBASE_APPLE_DIR") {
        return Ok(dir.into());
    }
    let home = env::var_os("HOME").context("HOME is not set")?;
    Ok(Path::new(&home)
        .join("Library/Caches/nsh-firebase/apple")
        .join(VERSION.trim()))
}

pub(crate) fn is_present(root: &Path, triple: &str) -> bool {
    root.join(triple).join(BRIDGE).is_file()
}

pub(crate) fn fetch(lock: &Lock, root: &Path, triple: &str) -> Result<bool> {
    if is_present(root, triple) {
        return Ok(true);
    }
    let Some(archive) = lock.archives.get(triple) else {
        return Ok(false);
    };
    fs::create_dir_all(root).with_context(|| format!("create {}", root.display()))?;
    let staging = tempfile::tempdir_in(root).context("create a staging directory")?;
    let file = download::verified(&archive.url, &archive.sha256)?;
    unpack(file.path(), staging.path()).with_context(|| format!("unpack {}", archive.url))?;
    let (slice, cpu) = slice(triple)?;
    let macos = triple.ends_with("-darwin");
    for google in &lock.google {
        let target = staging.path().join(format!("lib{}.a", google.name));
        if !target.is_file() && !(macos && google.name == NOT_ON_MACOS) {
            let file = download::verified(&google.url, &google.sha256)?;
            let name = &google.name;
            let entry = if macos {
                format!("{name}.xcframework/{slice}/{name}.framework/Versions/A/{name}")
            } else {
                format!("{name}.xcframework/{slice}/{name}.framework/{name}")
            };
            let binary = framework(file.path(), &entry, cpu)
                .with_context(|| format!("unpack {}", google.url))?;
            fs::write(&target, binary).with_context(|| format!("write {}", target.display()))?;
        }
    }
    if !staging.path().join(BRIDGE).is_file() {
        bail!("{} holds no {BRIDGE}", archive.url);
    }
    let target = root.join(triple);
    let _ = fs::remove_dir_all(&target);
    let staged = staging.keep();
    fs::rename(&staged, &target)
        .with_context(|| format!("move {} into place", target.display()))?;
    Ok(true)
}

fn slice(triple: &str) -> Result<(&'static str, u32)> {
    match triple {
        "aarch64-apple-ios" => Ok(("ios-arm64", CPU_ARM64)),
        "aarch64-apple-ios-sim" => Ok(("ios-arm64_x86_64-simulator", CPU_ARM64)),
        "aarch64-apple-darwin" => Ok(("macos-arm64_x86_64", CPU_ARM64)),
        "x86_64-apple-darwin" => Ok(("macos-arm64_x86_64", CPU_X86_64)),
        _ => bail!("Firebase has no archives for {triple}"),
    }
}

fn unpack(path: &Path, dir: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        let Some(name) = entry.enclosed_name() else {
            bail!("an entry leaves the archive");
        };
        let Some(name) = name.file_name().filter(|_| entry.is_file()) else {
            continue;
        };
        let mut file = fs::File::create(dir.join(name))?;
        std::io::copy(&mut entry, &mut file)?;
    }
    Ok(())
}

fn framework(path: &Path, entry: &str, cpu: u32) -> Result<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
    let mut bytes = Vec::new();
    zip.by_name(entry)
        .with_context(|| format!("it holds no {entry}"))?
        .read_to_end(&mut bytes)?;
    thin(&bytes, cpu).map(<[u8]>::to_vec)
}

fn thin(bytes: &[u8], cpu: u32) -> Result<&[u8]> {
    let word = |at: usize| {
        let word = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_be_bytes(word))
    };
    if word(0) != Some(FAT) {
        return Ok(bytes);
    }
    for index in 0..word(4).unwrap_or(0) as usize {
        let header = 8 + index * 20;
        if word(header) == Some(cpu) {
            let range = word(header + 8).zip(word(header + 12));
            let slice = range.and_then(|(start, length)| {
                let start = start as usize;
                bytes.get(start..start.checked_add(length as usize)?)
            });
            return slice.context("the slice of this target is cut short");
        }
    }
    bail!("it holds no slice for this target")
}

pub(crate) fn build(native: &Path, triple: &str) -> Result<()> {
    let script = native.join("../../scripts/native/build-apple.sh");
    if !script.is_file() {
        bail!(
            "--build-apple needs a checkout of nsh-firebase: {} does not exist",
            script.display()
        );
    }
    let status = Command::new(&script)
        .arg(triple)
        .status()
        .with_context(|| format!("run {}", script.display()))?;
    if !status.success() {
        bail!("{} failed for {triple}", script.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::write::SimpleFileOptions;

    use super::*;
    use crate::download::tests::{sha256_of, url_of};

    fn zip_of(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, bytes) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    fn fat(parts: &[(u32, &[u8])]) -> Vec<u8> {
        let mut head = Vec::new();
        let mut body = Vec::new();
        let start = 8 + parts.len() * 20;
        head.extend(FAT.to_be_bytes());
        head.extend((parts.len() as u32).to_be_bytes());
        for (cpu, bytes) in parts {
            let at = (start + body.len()) as u32;
            for word in [*cpu, 0, at, bytes.len() as u32, 3] {
                head.extend(word.to_be_bytes());
            }
            body.extend_from_slice(bytes);
        }
        head.extend(body);
        head
    }

    fn lock_in(dir: &Path, bridge: &[(&str, &[u8])]) -> Lock {
        let archive = dir.join("sim.zip");
        zip_of(&archive, bridge);
        let google = dir.join("FirebaseAnalytics.zip");
        let binary = fat(&[(0x0100_0007, b"intel"), (CPU_ARM64, b"arm")]);
        let entry = "FirebaseAnalytics.xcframework/ios-arm64_x86_64-simulator/FirebaseAnalytics.framework/FirebaseAnalytics";
        zip_of(&google, &[(entry, &binary)]);
        Lock {
            archives: BTreeMap::from([(
                TRIPLES[1].to_owned(),
                Archive {
                    url: url_of(&archive),
                    sha256: sha256_of(&archive),
                },
            )]),
            google: vec![Google {
                name: "FirebaseAnalytics".to_owned(),
                url: url_of(&google),
                sha256: sha256_of(&google),
            }],
        }
    }

    #[test]
    fn verified_archives_land_in_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let lock = lock_in(dir.path(), &[(BRIDGE, b"bridge")]);
        let root = dir.path().join("cache");
        assert!(fetch(&lock, &root, TRIPLES[1]).unwrap());
        let read = |name| fs::read(root.join(TRIPLES[1]).join(name)).unwrap();
        assert_eq!(read(BRIDGE), b"bridge");
        assert_eq!(read("libFirebaseAnalytics.a"), b"arm");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    }

    #[test]
    fn a_macos_archive_is_fetched_and_thinned_to_its_target() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("mac.zip");
        zip_of(&archive, &[(BRIDGE, b"bridge")]);
        let google = dir.path().join("FirebaseAnalytics.zip");
        let binary = fat(&[(0x0100_0007, b"intel"), (CPU_ARM64, b"arm")]);
        let entry = "FirebaseAnalytics.xcframework/macos-arm64_x86_64/FirebaseAnalytics.framework/Versions/A/FirebaseAnalytics";
        zip_of(&google, &[(entry, &binary)]);
        let triple = "x86_64-apple-darwin";
        let lock = Lock {
            archives: BTreeMap::from([(
                triple.to_owned(),
                Archive {
                    url: url_of(&archive),
                    sha256: sha256_of(&archive),
                },
            )]),
            google: vec![
                Google {
                    name: "FirebaseAnalytics".to_owned(),
                    url: url_of(&google),
                    sha256: sha256_of(&google),
                },
                Google {
                    name: "GoogleAdsOnDeviceConversion".to_owned(),
                    url: "file:///nowhere/GoogleAdsOnDeviceConversion.zip".to_owned(),
                    sha256: String::new(),
                },
            ],
        };
        let root = dir.path().join("cache");
        assert!(fetch(&lock, &root, triple).unwrap());
        let library = fs::read(root.join(triple).join("libFirebaseAnalytics.a")).unwrap();
        assert_eq!(library, b"intel");
    }

    #[test]
    fn a_tampered_archive_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let lock = lock_in(dir.path(), &[(BRIDGE, b"bridge")]);
        zip_of(
            &dir.path().join("FirebaseAnalytics.zip"),
            &[("x", b"other")],
        );
        let root = dir.path().join("cache");
        assert!(fetch(&lock, &root, TRIPLES[1]).is_err());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }

    #[test]
    fn an_archive_without_the_bridge_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let lock = lock_in(dir.path(), &[("libOther.a", b"other")]);
        let root = dir.path().join("cache");
        let error = fetch(&lock, &root, TRIPLES[1]).unwrap_err();
        assert!(error.to_string().contains(BRIDGE), "{error}");
    }

    #[test]
    fn a_triple_without_an_archive_is_not_fetched() {
        let dir = tempfile::tempdir().unwrap();
        let lock = lock_in(dir.path(), &[(BRIDGE, b"bridge")]);
        assert!(!fetch(&lock, dir.path(), TRIPLES[0]).unwrap());
    }

    #[test]
    fn the_shipped_lock_names_googles_binaries() {
        let names: Vec<String> = lock()
            .unwrap()
            .google
            .into_iter()
            .map(|one| one.name)
            .collect();
        assert_eq!(
            names,
            [
                "FirebaseAnalytics",
                "GoogleAppMeasurement",
                "GoogleAppMeasurementIdentitySupport",
                "GoogleAdsOnDeviceConversion",
            ]
        );
    }

    #[test]
    fn a_cut_fat_binary_is_refused() {
        let binary = fat(&[(CPU_ARM64, b"arm")]);
        assert!(thin(&binary[..binary.len() - 1], CPU_ARM64).is_err());
        assert!(thin(&fat(&[(CPU_X86_64, b"intel")]), CPU_ARM64).is_err());
    }
}
