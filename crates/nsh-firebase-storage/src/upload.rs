use std::{cell::RefCell, ops::Deref, rc::Rc};

use nsh_core::{element::HttpResponse, platform::HttpRequest};
use nsh_firebase_core::FirebaseError;

use crate::{
    files::{LocalFile, open_local_file, read_slice, remove_copy},
    retry::{Backoff, Failure},
    storage::{StorageRef, json_of},
    task::{Run, StorageTask, Transfer, TransferFuture, spawn_detached},
    transport::{Kind, StorageRequest},
    wire::{self, ObjectMetadata, SettableMetadata},
};

pub use crate::task::{UploadProgress, UploadState};

pub(crate) enum Origin {
    Bytes {
        bytes: Rc<Vec<u8>>,
        content_type: Option<String>,
    },
    Path(String),
}

#[derive(Clone)]
enum Source {
    Bytes {
        bytes: Rc<Vec<u8>>,
        content_type: Option<String>,
    },
    File(LocalFile),
}

impl Source {
    fn size(&self) -> u64 {
        match self {
            Self::Bytes { bytes, .. } => bytes.len() as u64,
            Self::File(file) => file.size,
        }
    }

    fn content_type(&self) -> Option<&str> {
        match self {
            Self::Bytes { content_type, .. } => content_type.as_deref(),
            Self::File(file) => file.content_type.as_deref(),
        }
    }

    async fn slice(&self, start: u64, end: u64) -> Result<Vec<u8>, FirebaseError> {
        match self {
            Self::Bytes { bytes, .. } => Ok(bytes[start as usize..end as usize].to_vec()),
            Self::File(file) => read_slice(&file.path, start, (end - start) as usize).await,
        }
    }
}

struct Upload {
    reference: StorageRef,
    origin: Origin,
    metadata: SettableMetadata,
    session: RefCell<Option<String>>,
    source: RefCell<Option<Source>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UploadTask {
    task: StorageTask,
    upload: UploadHandle,
}

#[derive(Clone)]
struct UploadHandle(Rc<Upload>);

impl PartialEq for UploadHandle {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for UploadHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Upload")
    }
}

impl Deref for UploadTask {
    type Target = StorageTask;

    fn deref(&self) -> &StorageTask {
        &self.task
    }
}

impl UploadTask {
    pub(crate) fn start(
        reference: StorageRef,
        origin: Origin,
        metadata: SettableMetadata,
        session_url: Option<String>,
    ) -> Self {
        let total = match &origin {
            Origin::Bytes { bytes, .. } => bytes.len() as u64,
            Origin::Path(_) => 0,
        };
        let described = metadata.described(reference.bucket(), reference.full_path());
        let upload = Rc::new(Upload {
            reference: reference.clone(),
            origin,
            metadata,
            session: RefCell::new(session_url),
            source: RefCell::new(None),
        });
        let transfer: Rc<dyn Transfer> = upload.clone();
        Self {
            task: StorageTask::start(transfer, reference, described, total),
            upload: UploadHandle(upload),
        }
    }

    pub fn session_url(&self) -> Option<String> {
        self.upload.0.session.borrow().clone()
    }
}

impl Transfer for Upload {
    fn transfer(self: Rc<Self>, run: Run) -> TransferFuture {
        Box::pin(async move {
            let result = self.upload(&run).await;
            self.release().await;
            result
        })
    }

    fn canceled(&self) {
        if let Some(path) = self.copy() {
            spawn_detached(remove_copy(path));
        }
        let Some(session) = self.session.borrow().clone() else {
            return;
        };
        let reference = self.reference.clone();
        spawn_detached(async move {
            let request =
                HttpRequest::post(session, Vec::new()).header("X-Goog-Upload-Command", "cancel");
            let _ = attempt(&reference, request).await;
        });
    }
}

async fn attempt(reference: &StorageRef, request: HttpRequest) -> Result<HttpResponse, Failure> {
    let request = StorageRequest {
        kind: Kind::Upload,
        http: request,
        path: reference.full_path(),
        accept_status: None,
    };
    reference.storage().transport.attempt(&request).await
}

impl Upload {
    fn copy(&self) -> Option<String> {
        match self.source.borrow().as_ref() {
            Some(Source::File(file)) if file.copied => Some(file.path.clone()),
            _ => None,
        }
    }

    async fn release(&self) {
        if let Some(path) = self.copy() {
            remove_copy(path).await;
        }
    }

    async fn upload(&self, run: &Run) -> Result<ObjectMetadata, FirebaseError> {
        self.reference.assert_object()?;
        let source = self.open().await?;
        run.report(run.bytes_transferred(), source.size()).await;
        let mut backoff = Backoff::default();
        let mut chunk_size = wire::CHUNK_SIZE;
        loop {
            match self
                .send_all(&source, run, &mut backoff, &mut chunk_size)
                .await
            {
                Ok(metadata) => return self.checked(metadata),
                Err(Failure::Fatal(error)) => return Err(error),
                Err(Failure::Transient(error)) => {
                    chunk_size = wire::CHUNK_SIZE;
                    let limit = self.reference.storage().max_upload_retry_time();
                    backoff.after_failure(error, limit).await?;
                }
            }
        }
    }

    async fn open(&self) -> Result<Source, FirebaseError> {
        if let Some(source) = self.source.borrow().clone() {
            return Ok(source);
        }
        let source = match &self.origin {
            Origin::Bytes {
                bytes,
                content_type,
            } => Source::Bytes {
                bytes: Rc::clone(bytes),
                content_type: content_type.clone(),
            },
            Origin::Path(path) => Source::File(open_local_file(path).await?),
        };
        self.source.replace(Some(source.clone()));
        Ok(source)
    }

    async fn session(&self, source: &Source) -> Result<String, Failure> {
        if let Some(session) = self.session.borrow().clone() {
            return Ok(session);
        }
        let content_type = self
            .metadata
            .content_type
            .as_deref()
            .or(source.content_type())
            .unwrap_or("application/octet-stream");
        let mut resource = self.metadata.resource();
        resource["name"] = self.reference.full_path().into();
        resource["contentType"] = content_type.into();
        let url = wire::start_url(
            &self.reference.storage().objects_base(),
            self.reference.full_path(),
        );
        let request = HttpRequest::post(url, resource.to_string())
            .header("X-Goog-Upload-Protocol", "resumable")
            .header("X-Goog-Upload-Command", "start")
            .header(
                "X-Goog-Upload-Header-Content-Length",
                source.size().to_string(),
            )
            .header("X-Goog-Upload-Header-Content-Type", content_type)
            .header("Content-Type", "application/json; charset=utf-8");
        let response = attempt(&self.reference, request).await?;
        upload_status(&response, &["active"])?;
        let session = response.header("X-Goog-Upload-URL").ok_or_else(|| {
            FirebaseError::new(
                wire::RETRY_LIMIT_EXCEEDED,
                "the start response has no X-Goog-Upload-URL",
            )
        })?;
        self.session.replace(Some(session.to_owned()));
        Ok(session.to_owned())
    }

    async fn send_all(
        &self,
        source: &Source,
        run: &Run,
        backoff: &mut Backoff,
        chunk_size: &mut usize,
    ) -> Result<ObjectMetadata, Failure> {
        let total = source.size();
        let session = self.session(source).await?;
        let query =
            HttpRequest::post(session.clone(), Vec::new()).header("X-Goog-Upload-Command", "query");
        let query = attempt(&self.reference, query).await?;
        let is_final = upload_status(&query, &["active", "final"])? == "final";
        let mut offset = size_received(&query)?;
        if offset > total || (is_final && offset != total) {
            return Err(Failure::Fatal(FirebaseError::new(
                wire::SERVER_FILE_WRONG_SIZE,
                format!("the server holds {offset} bytes of the {total} to upload"),
            )));
        }
        if is_final {
            return self.reference.get_metadata().await.map_err(Failure::Fatal);
        }
        run.report(offset, total).await;

        loop {
            let end = total.min(offset + *chunk_size as u64);
            let last = end == total;
            let command = match (offset == end, last) {
                (true, _) => "finalize",
                (false, true) => "upload, finalize",
                (false, false) => "upload",
            };
            let slice = source.slice(offset, end).await?;
            let request = HttpRequest::post(session.clone(), slice)
                .header("X-Goog-Upload-Command", command)
                .header("X-Goog-Upload-Offset", offset.to_string())
                .header("Content-Type", "application/octet-stream");
            let response = attempt(&self.reference, request).await?;
            let allowed: &[&str] = if last {
                &["final"]
            } else {
                &["active", "final"]
            };
            if upload_status(&response, allowed)? == "final" {
                return Ok(ObjectMetadata::parse(&json_of(&response)?));
            }
            offset = end;
            *backoff = Backoff::default();
            *chunk_size = (*chunk_size * 2).min(wire::MAX_CHUNK_SIZE);
            run.report(offset, total).await;
        }
    }

    fn checked(&self, metadata: ObjectMetadata) -> Result<ObjectMetadata, FirebaseError> {
        match (&self.metadata.md5_hash, &metadata.md5_hash) {
            (Some(expected), Some(found)) if expected != found => Err(FirebaseError::new(
                wire::INVALID_CHECKSUM,
                "the uploaded object has another MD5 hash than the one given",
            )),
            _ => Ok(metadata),
        }
    }
}

fn size_received(query: &HttpResponse) -> Result<u64, FirebaseError> {
    query
        .header("X-Goog-Upload-Size-Received")
        .and_then(|size| size.parse().ok())
        .ok_or_else(|| {
            FirebaseError::new(
                wire::RETRY_LIMIT_EXCEEDED,
                "the query response has no X-Goog-Upload-Size-Received",
            )
        })
}

fn upload_status<'a>(
    response: &'a HttpResponse,
    allowed: &[&str],
) -> Result<&'a str, FirebaseError> {
    let status = response.header("X-Goog-Upload-Status");
    status
        .filter(|status| allowed.contains(status))
        .ok_or_else(|| {
            FirebaseError::new(
                wire::RETRY_LIMIT_EXCEEDED,
                format!(
                    "the upload status is {}, not one of {}",
                    status.unwrap_or("missing"),
                    allowed.join("/")
                ),
            )
        })
}
