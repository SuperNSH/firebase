use nsh_core::prelude::*;

use crate::bridge::{NativeError, subscribe};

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
}

fn js_error(error: NativeError) -> JsError {
    JsError::Error(error.message).with_code(&error.code)
}
