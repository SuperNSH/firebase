use std::{
    fs::{File, OpenOptions},
    io::{Error, ErrorKind, Read, Result, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use nsh_core::prelude::{JsError, System};

pub(crate) const MAX_CHUNK: u64 = 16 * 1024 * 1024;
const COPIES: &str = "nsh-firebase-copies";
const UNAVAILABLE: &str = "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM";
const DENIED: &str = "ERR_ACCESS_DENIED";

pub(crate) fn size(path: &Path) -> Result<u64> {
    Ok(File::open(path)?.metadata()?.len())
}

pub(crate) fn read_chunk(path: &Path, offset: u64, length: u64) -> Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.take(length).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn write_chunk(path: &Path, offset: u64, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|dir| offset == 0 && !dir.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(offset == 0)
        .open(path)?;
    if file.seek(SeekFrom::End(0))? != offset {
        return Err(Error::from(ErrorKind::InvalidInput));
    }
    file.write_all(bytes)
}

pub(crate) fn copy_to_remove(path: &str) -> std::result::Result<PathBuf, JsError> {
    let path_of = Path::new(path);
    if path_of.is_absolute()
        && path_of.file_name().is_some()
        && path_of
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|folder| folder == COPIES)
    {
        Ok(path_of.to_path_buf())
    } else {
        Err(refused(
            DENIED,
            "only the copy of a picked file is removed",
            path,
        ))
    }
}

pub(crate) fn writable(sys: &System, path: &str) -> std::result::Result<PathBuf, JsError> {
    let Some(data) = &sys.data_dir else {
        return Err(refused(
            UNAVAILABLE,
            "this platform has no files to write",
            path,
        ));
    };
    sys.access
        .authorize_file_with_paths(Path::new(path), data, &sys.paths, true)
        .map_err(|_| {
            refused(
                DENIED,
                "capabilities.fs.write does not grant this file",
                path,
            )
        })
}

pub(crate) fn whole(number: f64, limit: u64) -> std::result::Result<u64, JsError> {
    if number.fract() == 0.0 && number >= 0.0 && number <= limit as f64 {
        Ok(number as u64)
    } else {
        Err(JsError::Range(format!(
            "a file position is a whole number from 0 to {limit}"
        )))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn run<T: Send + 'static>(
    path: String,
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> std::result::Result<T, JsError> {
    nsh_core::prelude::blocking(work)
        .await
        .unwrap_or_else(|_| Err(Error::from(ErrorKind::Other)))
        .map_err(|error| JsError::from(error).with("path", path))
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn run<T>(
    path: String,
    _work: impl FnOnce() -> Result<T>,
) -> std::result::Result<T, JsError> {
    Err(refused(UNAVAILABLE, "this platform has no files", &path))
}

fn refused(code: &str, message: &str, path: &str) -> JsError {
    JsError::Error(message.to_owned())
        .with_code(code)
        .with("path", path)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("nshfb-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn a_file_is_written_and_read_in_chunks() {
        let path = scratch("chunks");
        write_chunk(&path, 0, b"hello ").unwrap();
        write_chunk(&path, 6, b"world").unwrap();
        assert_eq!(size(&path).unwrap(), 11);
        assert_eq!(read_chunk(&path, 3, 5).unwrap(), b"lo wo");
        assert_eq!(read_chunk(&path, 9, 100).unwrap(), b"ld");
        assert_eq!(read_chunk(&path, 50, 10).unwrap(), b"");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_chunk_at_the_wrong_place_writes_nothing() {
        let path = scratch("gap");
        write_chunk(&path, 0, b"abc").unwrap();
        for offset in [2, 5] {
            let error = write_chunk(&path, offset, b"x").unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidInput);
        }
        assert_eq!(read_chunk(&path, 0, 10).unwrap(), b"abc");
        write_chunk(&path, 0, b"z").unwrap();
        assert_eq!(read_chunk(&path, 0, 10).unwrap(), b"z");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn only_a_picked_file_copy_is_removed() {
        let folder = std::env::temp_dir().join(COPIES);
        let copy = folder.join("a.jpg");
        assert!(copy_to_remove(copy.to_str().unwrap()).is_ok());
        for other in [
            std::env::temp_dir().join("a.jpg"),
            folder.join(".."),
            PathBuf::from(COPIES).join("a.jpg"),
            folder.join("deeper").join("a.jpg"),
        ] {
            assert!(
                copy_to_remove(other.to_str().unwrap()).is_err(),
                "{other:?}"
            );
        }
    }

    #[test]
    fn an_app_without_a_data_directory_writes_nothing() {
        assert!(writable(&System::default(), "/etc/hosts").is_err());
    }

    #[test]
    fn a_position_is_a_whole_number_in_range() {
        assert_eq!(whole(5.0, 10).unwrap(), 5);
        for wrong in [-1.0, 0.5, 11.0, f64::NAN, f64::INFINITY] {
            assert!(whole(wrong, 10).is_err(), "{wrong}");
        }
    }
}
