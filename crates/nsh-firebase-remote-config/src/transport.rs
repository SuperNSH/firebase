use std::future::Future;
use std::pin::Pin;

use serde_json::Value as JsonValue;

use nsh_firebase_core::FirebaseError;

pub trait Transport: Send + Sync {
    fn fetch_template<'a>(
        &'a self,
    ) -> Pin<Box<dyn Future<Output = Result<JsonValue, FirebaseError>> + 'a>>;
}
