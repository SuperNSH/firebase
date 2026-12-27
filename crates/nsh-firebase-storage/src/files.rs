use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
};

use nsh_firebase_core::{
    FirebaseError, LogLevel, call, default_host, logging::log, wire_gen as wire_calls,
};

use crate::{
    paths::last_component,
    wire::{CANNOT_SLICE_BLOB, FILE_NOT_FOUND, UNKNOWN},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LocalFile {
    pub path: String,
    pub size: u64,
    pub content_type: Option<String>,
    pub copied: bool,
}

pub(crate) fn content_type_of(path: &str) -> Option<&'static str> {
    let (_, extension) = last_component(path).rsplit_once('.')?;
    Some(match extension.to_ascii_lowercase().as_str() {
        "css" => "text/css",
        "csv" => "text/csv",
        "gif" => "image/gif",
        "heic" => "image/heic",
        "html" => "text/html",
        "jpeg" | "jpg" => "image/jpeg",
        "json" => "application/json",
        "m4a" => "audio/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "txt" => "text/plain",
        "wav" => "audio/wav",
        "webm" => "video/webm",
        "webp" => "image/webp",
        "xml" => "text/xml",
        "zip" => "application/zip",
        _ => return None,
    })
}

pub(crate) fn local_path(path: &str) -> &str {
    path.strip_prefix("file://").unwrap_or(path)
}

fn file_error(error: &io::Error) -> FirebaseError {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::IsADirectory | io::ErrorKind::NotADirectory => {
            FirebaseError::new(FILE_NOT_FOUND, "there is no file at the path")
        }
        _ => FirebaseError::new(UNKNOWN, "the file could not be read or written"),
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, FirebaseError> + Send + 'static,
) -> Result<T, FirebaseError> {
    nsh_core::prelude::blocking(work)
        .await
        .unwrap_or_else(|_| Err(FirebaseError::new(UNKNOWN, "the file work stopped")))
}

#[cfg(target_arch = "wasm32")]
async fn off_thread<T: Send + 'static>(
    _work: impl FnOnce() -> Result<T, FirebaseError> + Send + 'static,
) -> Result<T, FirebaseError> {
    Err(FirebaseError::new(
        nsh_firebase_core::error::UNAVAILABLE,
        "a page has no files",
    ))
}

pub(crate) async fn open_local_file(path: &str) -> Result<LocalFile, FirebaseError> {
    if path.starts_with("content://") || path.starts_with("ph://") {
        let args = wire_calls::StorageCopyUriArgs {
            uri: path.to_owned(),
        };
        let copy = call::<wire_calls::StorageCopyUri>(&*default_host(), &args).await?;
        let content_type = copy
            .content_type
            .or_else(|| content_type_of(&copy.path).map(str::to_owned));
        let file = sized(copy.path, content_type).await?;
        return Ok(LocalFile {
            copied: true,
            ..file
        });
    }
    let path = local_path(path).to_owned();
    let content_type = content_type_of(&path).map(str::to_owned);
    sized(path, content_type).await
}

async fn sized(path: String, content_type: Option<String>) -> Result<LocalFile, FirebaseError> {
    off_thread(move || {
        let about = fs::metadata(&path).map_err(|error| file_error(&error))?;
        if !about.is_file() {
            return Err(FirebaseError::new(
                FILE_NOT_FOUND,
                "there is no file at the path",
            ));
        }
        Ok(LocalFile {
            path,
            size: about.len(),
            content_type,
            copied: false,
        })
    })
    .await
}

pub(crate) async fn remove_copy(path: String) {
    let removed =
        off_thread(move || fs::remove_file(path).map_err(|error| file_error(&error))).await;
    if let Err(error) = removed {
        log(LogLevel::Debug, "storage", &error.to_string());
    }
}

pub(crate) async fn read_slice(
    path: &str,
    start: u64,
    length: usize,
) -> Result<Vec<u8>, FirebaseError> {
    let path = path.to_owned();
    off_thread(move || {
        let read = || -> io::Result<Vec<u8>> {
            let mut file = File::open(&path)?;
            file.seek(SeekFrom::Start(start))?;
            let mut bytes = vec![0; length];
            file.read_exact(&mut bytes)?;
            Ok(bytes)
        };
        read().map_err(|error| match error.kind() {
            io::ErrorKind::UnexpectedEof => {
                FirebaseError::new(CANNOT_SLICE_BLOB, "the file is shorter than when it opened")
            }
            _ => file_error(&error),
        })
    })
    .await
}

pub(crate) async fn create(path: &str) -> Result<(), FirebaseError> {
    let path = path.to_owned();
    off_thread(move || {
        File::create(&path)
            .map(drop)
            .map_err(|error| file_error(&error))
    })
    .await
}

pub(crate) async fn write_slice(
    path: &str,
    start: u64,
    bytes: Vec<u8>,
) -> Result<(), FirebaseError> {
    let path = path.to_owned();
    off_thread(move || {
        let write = || -> io::Result<()> {
            let mut file = OpenOptions::new().write(true).open(&path)?;
            file.seek(SeekFrom::Start(start))?;
            file.write_all(&bytes)
        };
        write().map_err(|error| file_error(&error))
    })
    .await
}

pub(crate) async fn rename(from: &str, to: &str) -> Result<(), FirebaseError> {
    let (from, to) = (from.to_owned(), to.to_owned());
    off_thread(move || fs::rename(from, to).map_err(|error| file_error(&error))).await
}

pub(crate) async fn remove(path: &str) {
    let path = path.to_owned();
    let _ = off_thread(move || fs::remove_file(path).map_err(|error| file_error(&error))).await;
}
