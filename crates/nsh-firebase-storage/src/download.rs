use std::{cell::RefCell, rc::Rc};

use nsh_core::platform::HttpRequest;
use nsh_firebase_core::FirebaseError;

use crate::{
    files,
    storage::{Media, StorageRef},
    task::{Run, StorageTask, Transfer, TransferFuture, spawn_detached},
    wire::{CHUNK_SIZE, MAX_CHUNK_SIZE, ObjectMetadata, UNKNOWN},
};

pub type DownloadTask = StorageTask;

const PARTIAL_CONTENT: u16 = 206;

#[derive(Clone)]
pub(crate) struct RangeReader {
    reference: StorageRef,
    limit: u64,
    offset: u64,
    chunk_size: usize,
    metadata: Option<ObjectMetadata>,
    etag: Option<String>,
}

impl RangeReader {
    pub fn new(reference: StorageRef, limit: Option<u64>) -> Self {
        Self {
            reference,
            limit: limit.unwrap_or(u64::MAX),
            offset: 0,
            chunk_size: CHUNK_SIZE,
            metadata: None,
            etag: None,
        }
    }

    async fn open(&mut self) -> Result<ObjectMetadata, FirebaseError> {
        if let Some(metadata) = &self.metadata {
            return Ok(metadata.clone());
        }
        let metadata = self.reference.get_metadata().await?;
        self.metadata = Some(metadata.clone());
        Ok(metadata)
    }

    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, FirebaseError> {
        let metadata = self.open().await?;
        let total = metadata.size.unwrap_or(0).min(self.limit);
        if self.offset >= total {
            return Ok(None);
        }
        let end = total.min(self.offset + self.chunk_size as u64);
        let ranged = matches!(
            metadata.content_encoding.as_deref(),
            None | Some("identity")
        );
        let response = self
            .reference
            .media(Media {
                range: ranged.then(|| (self.offset, end - 1)),
                accept_status: None,
            })
            .await?;
        let etag = response.header("ETag").map(str::to_owned);
        if self.etag.is_some() && etag.is_some() && self.etag != etag {
            return Err(FirebaseError::new(
                UNKNOWN,
                "the object changed while it was downloaded",
            ));
        }
        self.etag = etag;
        if response.status() != PARTIAL_CONTENT {
            let length = (response.body.len() as u64).min(self.limit) as usize;
            let start = (self.offset as usize).min(length);
            self.offset = u64::MAX;
            return Ok(Some(response.body[start..length].to_vec()));
        }
        if response.body.is_empty() {
            return Err(FirebaseError::new(
                UNKNOWN,
                "the object ended before its size",
            ));
        }
        self.offset = self.offset.saturating_add(response.body.len() as u64);
        self.chunk_size = (self.chunk_size * 2).min(MAX_CHUNK_SIZE);
        Ok(Some(response.body))
    }
}

pub struct StorageStream {
    reader: RangeReader,
    ended: bool,
}

impl StorageStream {
    pub(crate) fn new(reference: StorageRef, limit: Option<u64>) -> Self {
        Self {
            reader: RangeReader::new(reference, limit),
            ended: false,
        }
    }

    pub async fn next(&mut self) -> Option<Result<Vec<u8>, FirebaseError>> {
        if self.ended {
            return None;
        }
        let next = self.reader.next().await.transpose();
        self.ended = !matches!(next, Some(Ok(_)));
        next
    }
}

struct Download {
    reference: StorageRef,
    path: String,
    progress: RefCell<Option<Progress>>,
}

#[derive(Clone)]
struct Progress {
    reader: RangeReader,
    written: u64,
}

pub(crate) fn start(reference: StorageRef, path: &str) -> DownloadTask {
    let metadata = ObjectMetadata::named(reference.bucket(), reference.full_path());
    let download = Rc::new(Download {
        reference: reference.clone(),
        path: files::local_path(path).to_owned(),
        progress: RefCell::new(None),
    });
    StorageTask::start(download, reference, metadata, 0)
}

impl Transfer for Download {
    fn transfer(self: Rc<Self>, run: Run) -> TransferFuture {
        Box::pin(async move {
            let downloaded = self.download(&run).await;
            if downloaded.is_err() {
                files::remove(&self.part()).await;
            }
            downloaded
        })
    }

    fn canceled(&self) {
        let part = self.part();
        spawn_detached(async move { files::remove(&part).await });
    }
}

impl Download {
    fn part(&self) -> String {
        format!("{}.part", self.path)
    }

    async fn download(&self, run: &Run) -> Result<ObjectMetadata, FirebaseError> {
        self.reference.assert_object()?;
        let part = self.part();
        let resumed = self.progress.borrow().clone();
        let mut progress = match resumed {
            Some(progress) => progress,
            None => {
                files::create(&part).await?;
                Progress {
                    reader: RangeReader::new(self.reference.clone(), None),
                    written: 0,
                }
            }
        };
        let metadata = progress.reader.open().await?;
        let size = metadata.size.unwrap_or(0);
        run.describe(metadata.clone());
        run.report(progress.written, size).await;
        while let Some(bytes) = progress.reader.next().await? {
            let length = bytes.len() as u64;
            files::write_slice(&part, progress.written, bytes).await?;
            progress.written += length;
            self.progress.replace(Some(progress.clone()));
            run.report(progress.written, size).await;
        }
        files::rename(&part, &self.path).await?;
        Ok(metadata)
    }
}

pub(crate) fn ranged(request: HttpRequest, range: Option<(u64, u64)>) -> HttpRequest {
    match range {
        Some((first, last)) => request.header("Range", format!("bytes={first}-{last}")),
        None => request,
    }
}
