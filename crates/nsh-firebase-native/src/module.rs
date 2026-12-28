use nsh_core::prelude::*;

use crate::{
    bridge::{NativeError, subscribe},
    files,
};

const MAX_POSITION: u64 = 1 << 53;

#[module]
pub struct FirebaseNative;

#[module]
impl FirebaseNative {
    pub fn available() -> bool {
        crate::available()
    }

    pub fn capabilities() -> String {
        crate::capabilities()
    }

    pub async fn call(name: String, json: String) -> Result<String, JsError> {
        crate::call(&name, &json).await.map_err(js_error)
    }

    pub fn listen(
        #[args(event, json)] listener: Callback<(String, String)>,
        cx: CallCx<'_>,
    ) -> Stop {
        let mut events = subscribe();
        let subscription = events.subscription();
        let cleanup = cx.on_cleanup({
            let subscription = subscription.clone();
            move || subscription.stop()
        });
        cx.start(async move {
            while let Some(event) = events.next().await {
                listener.post((event.name, event.json));
            }
            cleanup.release();
        });
        Stop::new(move || subscription.stop())
    }

    pub async fn file_size(path: String, sys: System) -> Result<f64, JsError> {
        let real = sys.readable_file(&path)?;
        let size = files::run(path, move || files::size(&real)).await?;
        Ok(size as f64)
    }

    pub async fn read_file(
        path: String,
        offset: f64,
        length: f64,
        sys: System,
    ) -> Result<Vec<u8>, JsError> {
        let offset = files::whole(offset, MAX_POSITION)?;
        let length = files::whole(length, files::MAX_CHUNK)?;
        let real = sys.readable_file(&path)?;
        files::run(path, move || files::read_chunk(&real, offset, length)).await
    }

    pub async fn write_file(
        path: String,
        offset: f64,
        bytes: Vec<u8>,
        sys: System,
    ) -> Result<(), JsError> {
        let offset = files::whole(offset, MAX_POSITION)?;
        files::whole(bytes.len() as f64, files::MAX_CHUNK)?;
        let real = files::writable(&sys, &path)?;
        files::run(path, move || files::write_chunk(&real, offset, &bytes)).await
    }

    pub async fn rename_file(from: String, to: String, sys: System) -> Result<(), JsError> {
        let source = files::writable(&sys, &from)?;
        let target = files::writable(&sys, &to)?;
        files::run(to, move || std::fs::rename(source, target)).await
    }

    pub async fn remove_file(path: String, sys: System) -> Result<(), JsError> {
        let real = files::writable(&sys, &path)?;
        files::run(path, move || std::fs::remove_file(real)).await
    }

    pub async fn remove_copy(path: String) -> Result<(), JsError> {
        let real = files::copy_to_remove(&path)?;
        files::run(path, move || std::fs::remove_file(real)).await
    }
}

fn js_error(error: NativeError) -> JsError {
    let message = match error.details {
        Some(_) => format!("nshfb2:{}", error.to_payload()),
        None => error.message,
    };
    JsError::Error(message).with_code(&error.code)
}
