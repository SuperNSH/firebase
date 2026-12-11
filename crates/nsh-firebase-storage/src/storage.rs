use std::{rc::Rc, sync::Arc, time::Duration};

use nsh_core::{element::HttpResponse, platform::HttpRequest};
use nsh_firebase_core::{
    EmulatedService, EmulatorEndpoint, FirebaseApp, FirebaseError, FirebaseService,
};
use serde_json::Value as JsonValue;

use crate::{
    download::{self, DownloadTask, StorageStream},
    paths,
    strings::{StringFormat, string_data},
    transport::{Kind, StorageRequest, StorageTransport},
    upload::{Origin, UploadTask},
    wire::{self, ListResult, ObjectMetadata, SettableMetadata},
};

const RANGE_NOT_SATISFIABLE: u16 = 416;
const MAX_LIST_RESULTS: u32 = 1000;

#[derive(Clone)]
pub struct FirebaseStorage {
    app: Arc<FirebaseApp>,
    bucket: String,
    pub(crate) transport: StorageTransport,
}

#[derive(Clone)]
pub struct StorageListResult {
    pub prefixes: Vec<StorageRef>,
    pub items: Vec<StorageRef>,
    pub next_page_token: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListOptions {
    pub max_results: Option<u32>,
    pub page_token: Option<String>,
}

impl FirebaseStorage {
    pub fn new(app: &Arc<FirebaseApp>) -> Result<Self, FirebaseError> {
        let bucket = app.options.storage_bucket.as_deref().unwrap_or_default();
        if bucket.is_empty() {
            return Err(FirebaseError::new(
                wire::NO_DEFAULT_BUCKET,
                "FirebaseOptions.storageBucket is empty",
            ));
        }
        Self::with_bucket(app, bucket)
    }

    pub fn with_bucket(app: &Arc<FirebaseApp>, bucket_url: &str) -> Result<Self, FirebaseError> {
        Ok(Self {
            app: Arc::clone(app),
            bucket: paths::bucket_name(bucket_url)?,
            transport: StorageTransport::new(app),
        })
    }

    pub fn with_auth(mut self, auth: impl Fn() -> Option<String> + Send + Sync + 'static) -> Self {
        self.transport.set_auth(Arc::new(auth));
        self
    }

    pub fn app(&self) -> &Arc<FirebaseApp> {
        &self.app
    }

    pub fn bucket(&self) -> &str {
        &self.bucket
    }

    pub fn connect_emulator(&self, host: &str, port: u16) {
        self.app.connect_emulator(
            EmulatedService::Storage,
            EmulatorEndpoint {
                host: Some(host.to_owned()),
                port,
            },
        );
    }

    pub fn max_upload_retry_time(&self) -> Duration {
        self.transport.retry_time(Kind::Upload)
    }

    pub fn max_download_retry_time(&self) -> Duration {
        self.transport.retry_time(Kind::Download)
    }

    pub fn max_operation_retry_time(&self) -> Duration {
        self.transport.retry_time(Kind::Operation)
    }

    pub fn set_max_upload_retry_time(&self, time: Duration) {
        self.transport.set_retry_time(Kind::Upload, time);
    }

    pub fn set_max_download_retry_time(&self, time: Duration) {
        self.transport.set_retry_time(Kind::Download, time);
    }

    pub fn set_max_operation_retry_time(&self, time: Duration) {
        self.transport.set_retry_time(Kind::Operation, time);
    }

    pub fn r#ref(&self, path: &str) -> StorageRef {
        StorageRef {
            storage: self.clone(),
            path: paths::clean_path(path),
        }
    }

    pub fn ref_from_url(&self, url: &str) -> Result<StorageRef, FirebaseError> {
        let location = paths::location_of(url, &self.origin())?;
        let storage = Self {
            bucket: location.bucket,
            ..self.clone()
        };
        Ok(StorageRef {
            storage,
            path: location.path,
        })
    }

    fn origin(&self) -> String {
        self.app.service_url(FirebaseService::Storage, "")
    }

    pub(crate) fn objects_base(&self) -> String {
        wire::objects_base(&self.origin(), &self.bucket)
    }
}

#[derive(Clone)]
pub struct StorageRef {
    storage: FirebaseStorage,
    path: String,
}

impl std::fmt::Debug for StorageRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "StorageRef({self})")
    }
}

impl std::fmt::Display for StorageRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "gs://{}/{}", self.bucket(), self.path)
    }
}

#[derive(Default)]
pub(crate) struct Media {
    pub range: Option<(u64, u64)>,
    pub accept_status: Option<u16>,
}

impl StorageRef {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn full_path(&self) -> &str {
        &self.path
    }

    pub fn name(&self) -> &str {
        paths::last_component(&self.path)
    }

    pub fn bucket(&self) -> &str {
        self.storage.bucket()
    }

    pub fn storage(&self) -> &FirebaseStorage {
        &self.storage
    }

    pub fn root(&self) -> StorageRef {
        self.storage.r#ref("")
    }

    pub fn parent(&self) -> Option<StorageRef> {
        paths::parent_path(&self.path).map(|path| self.storage.r#ref(path))
    }

    pub fn child(&self, path: &str) -> StorageRef {
        self.storage.r#ref(&paths::child_path(&self.path, path))
    }

    pub(crate) fn assert_object(&self) -> Result<(), FirebaseError> {
        if self.path.is_empty() {
            return Err(FirebaseError::new(
                wire::INVALID_ARGUMENT,
                "the root of a bucket is not an object",
            ));
        }
        Ok(())
    }

    pub fn upload(&self, bytes: Vec<u8>, metadata: Option<SettableMetadata>) -> UploadTask {
        self.put_bytes(bytes, None, metadata, None)
    }

    pub fn resume_upload(&self, bytes: Vec<u8>, session_url: impl Into<String>) -> UploadTask {
        self.put_bytes(bytes, None, None, Some(session_url.into()))
    }

    pub fn put(&self, bytes: Vec<u8>, metadata: Option<SettableMetadata>) -> UploadTask {
        self.upload(bytes, metadata)
    }

    pub fn put_string(
        &self,
        text: &str,
        format: StringFormat,
        metadata: Option<SettableMetadata>,
    ) -> Result<UploadTask, FirebaseError> {
        let data = string_data(text, format)?;
        Ok(self.put_bytes(data.bytes, data.content_type, metadata, None))
    }

    pub fn put_file(&self, path: &str, metadata: Option<SettableMetadata>) -> UploadTask {
        UploadTask::start(
            self.clone(),
            Origin::Path(path.to_owned()),
            metadata.unwrap_or_default(),
            None,
        )
    }

    pub fn write_to_file(&self, path: &str) -> DownloadTask {
        download::start(self.clone(), path)
    }

    fn put_bytes(
        &self,
        bytes: Vec<u8>,
        content_type: Option<String>,
        metadata: Option<SettableMetadata>,
        session_url: Option<String>,
    ) -> UploadTask {
        let origin = Origin::Bytes {
            bytes: Rc::new(bytes),
            content_type,
        };
        UploadTask::start(
            self.clone(),
            origin,
            metadata.unwrap_or_default(),
            session_url,
        )
    }

    pub async fn download(&self) -> Result<Vec<u8>, FirebaseError> {
        Ok(self.media(Media::default()).await?.body)
    }

    pub async fn get_bytes(&self, max_size: Option<u64>) -> Result<Vec<u8>, FirebaseError> {
        let Some(max_size) = max_size else {
            return self.download().await;
        };
        let media = Media {
            range: Some((0, max_size.saturating_sub(1))),
            accept_status: Some(RANGE_NOT_SATISFIABLE),
        };
        let response = self.media(media).await?;
        if response.status() == RANGE_NOT_SATISFIABLE {
            return Ok(Vec::new());
        }
        let mut bytes = response.body;
        bytes.truncate(usize::try_from(max_size).unwrap_or(usize::MAX));
        Ok(bytes)
    }

    pub fn get_stream(&self, max_size: Option<u64>) -> StorageStream {
        StorageStream::new(self.clone(), max_size)
    }

    pub async fn download_url(&self) -> Result<String, FirebaseError> {
        let metadata = self.get_metadata().await?;
        metadata
            .download_url(&self.storage.origin())
            .ok_or_else(|| {
                FirebaseError::new(
                    wire::NO_DOWNLOAD_TOKEN,
                    format!("{} has no download token", self.path),
                )
            })
    }

    pub async fn get_metadata(&self) -> Result<ObjectMetadata, FirebaseError> {
        let response = self.operation(HttpRequest::get(self.object_url())).await?;
        Ok(ObjectMetadata::parse(&json_of(&response)?))
    }

    pub async fn update_metadata(
        &self,
        change: SettableMetadata,
    ) -> Result<ObjectMetadata, FirebaseError> {
        if change.md5_hash.is_some() {
            return Err(FirebaseError::new(
                wire::INVALID_ARGUMENT,
                "md5Hash can only be set by an upload",
            ));
        }
        let request = HttpRequest::new("PATCH", self.object_url())
            .body(change.resource().to_string())
            .header("Content-Type", "application/json; charset=utf-8");
        let response = self.operation(request).await?;
        Ok(ObjectMetadata::parse(&json_of(&response)?))
    }

    pub async fn list(
        &self,
        max_results: Option<u32>,
        page_token: Option<&str>,
    ) -> Result<ListResult, FirebaseError> {
        if max_results.is_some_and(|most| !(1..=MAX_LIST_RESULTS).contains(&most)) {
            return Err(FirebaseError::new(
                wire::INVALID_ARGUMENT,
                format!("maxResults is a whole number from 1 to {MAX_LIST_RESULTS}"),
            ));
        }
        let prefix = if self.path.is_empty() {
            String::new()
        } else {
            format!("{}/", self.path)
        };
        let mut url = format!(
            "{}?prefix={}&delimiter=/",
            self.storage.objects_base(),
            wire::encode_component(&prefix)
        );
        if let Some(token) = page_token {
            url.push_str(&format!("&pageToken={}", wire::encode_component(token)));
        }
        if let Some(max_results) = max_results {
            url.push_str(&format!("&maxResults={max_results}"));
        }
        let response = self
            .send(Kind::Operation, HttpRequest::get(url), None)
            .await?;
        Ok(ListResult::parse(&json_of(&response)?))
    }

    pub async fn list_page(
        &self,
        options: ListOptions,
    ) -> Result<StorageListResult, FirebaseError> {
        let page = self
            .list(options.max_results, options.page_token.as_deref())
            .await?;
        let refs = |paths: &[String]| paths.iter().map(|path| self.storage.r#ref(path)).collect();
        Ok(StorageListResult {
            prefixes: refs(&page.prefixes),
            items: refs(&page.items),
            next_page_token: page.next_page_token,
        })
    }

    pub async fn list_all(&self) -> Result<StorageListResult, FirebaseError> {
        let mut all = StorageListResult {
            prefixes: Vec::new(),
            items: Vec::new(),
            next_page_token: None,
        };
        let mut options = ListOptions {
            max_results: Some(MAX_LIST_RESULTS),
            page_token: None,
        };
        loop {
            let page = self.list_page(options.clone()).await?;
            all.prefixes.extend(page.prefixes);
            all.items.extend(page.items);
            match page.next_page_token {
                Some(token) => options.page_token = Some(token),
                None => return Ok(all),
            }
        }
    }

    pub async fn delete(&self) -> Result<(), FirebaseError> {
        self.operation(HttpRequest::new("DELETE", self.object_url()))
            .await
            .map(drop)
    }

    fn object_url(&self) -> String {
        wire::object_url(&self.storage.objects_base(), &self.path)
    }

    async fn operation(&self, request: HttpRequest) -> Result<HttpResponse, FirebaseError> {
        self.assert_object()?;
        self.send(Kind::Operation, request, None).await
    }

    pub(crate) async fn media(&self, media: Media) -> Result<HttpResponse, FirebaseError> {
        self.assert_object()?;
        let request = HttpRequest::get(format!("{}?alt=media", self.object_url()));
        let request = download::ranged(request, media.range);
        self.send(Kind::Download, request, media.accept_status)
            .await
    }

    async fn send(
        &self,
        kind: Kind,
        http: HttpRequest,
        accept_status: Option<u16>,
    ) -> Result<HttpResponse, FirebaseError> {
        let request = StorageRequest {
            kind,
            http,
            path: &self.path,
            accept_status,
        };
        self.storage.transport.request(&request).await
    }
}

pub(crate) fn json_of(response: &HttpResponse) -> Result<JsonValue, FirebaseError> {
    serde_json::from_slice(&response.body)
        .map_err(|_| FirebaseError::new(wire::UNKNOWN, "the response is not JSON"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refs_resolve_against_the_emulator_objects_url() {
        let app = nsh_firebase_core::initialize_app(
            nsh_firebase_core::FirebaseOptions::demo(),
            "storage-unit",
        )
        .unwrap();
        let storage = FirebaseStorage::new(&app).unwrap();
        assert_eq!(storage.r#ref("demo/upload.txt").path(), "demo/upload.txt");
        assert_eq!(storage.r#ref("/demo/upload.txt").path(), "demo/upload.txt");
        assert_eq!(storage.r#ref("").path(), "");
        assert_eq!(storage.r#ref("a/b/").path(), "a/b");
    }
}
