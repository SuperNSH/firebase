use nsh_core::prelude::*;
use tokio::sync::oneshot;

use super::{
    AuthSessionError, AuthSessionOutcome, AuthSessionRequest, expect_callback, wait_for_callback,
};

pub(super) async fn run(
    _id: u64,
    request: &AuthSessionRequest,
    mut cancelled: oneshot::Receiver<()>,
) -> Result<AuthSessionOutcome, AuthSessionError> {
    let mut callback = expect_callback(request);
    if !open_url(request.url.clone()).await {
        return Err(AuthSessionError::failed(
            "openAuthSession: the browser did not open the sign-in page",
        ));
    }
    wait_for_callback(&mut callback, &mut cancelled).await
}
