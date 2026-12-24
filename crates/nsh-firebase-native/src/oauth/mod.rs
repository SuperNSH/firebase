mod request;

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "ios", path = "ios.rs")]
#[cfg_attr(
    not(any(target_os = "android", target_os = "ios")),
    path = "desktop.rs"
)]
mod platform;

use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

use tokio::sync::oneshot;

pub(crate) use request::{AuthSessionError, AuthSessionOutcome, AuthSessionRequest, UNAVAILABLE};

static CURRENT: Mutex<Option<(u64, oneshot::Sender<()>)>> = Mutex::new(None);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn begin() -> (u64, oneshot::Receiver<()>) {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let (cancel, cancelled) = oneshot::channel();
    let earlier = CURRENT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace((id, cancel));
    if let Some((_, earlier)) = earlier {
        let _ = earlier.send(());
    }
    (id, cancelled)
}

fn end(id: u64) {
    let mut current = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    if current.as_ref().is_some_and(|(running, _)| *running == id) {
        *current = None;
    }
}

pub(crate) async fn open_auth_session(
    request: AuthSessionRequest,
) -> Result<AuthSessionOutcome, AuthSessionError> {
    request.check()?;
    let (id, cancelled) = begin();
    let result = platform::run(id, &request, cancelled).await;
    end(id);
    result
}

pub(crate) fn close_auth_session() {
    let current = CURRENT.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((_, cancel)) = current {
        let _ = cancel.send(());
    }
}

#[cfg(not(target_os = "ios"))]
fn expect_callback(request: &AuthSessionRequest) -> nsh_core::element::Answer<String> {
    nsh_core::element::next_url_scheme_open_for(request.scheme())
}

#[cfg(not(target_os = "ios"))]
async fn wait_for_callback(
    callback: &mut nsh_core::element::Answer<String>,
    cancelled: &mut oneshot::Receiver<()>,
) -> Result<AuthSessionOutcome, AuthSessionError> {
    tokio::select! {
        url = callback => Ok(AuthSessionOutcome::Completed(url)),
        _ = cancelled => Ok(AuthSessionOutcome::Cancelled),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_session_cancels_the_earlier() {
        let (first, mut first_cancelled) = begin();
        let (second, mut second_cancelled) = begin();
        assert!(first_cancelled.try_recv().is_ok());
        assert!(second_cancelled.try_recv().is_err());
        end(first);
        close_auth_session();
        assert!(second_cancelled.try_recv().is_ok());
        end(second);
        assert!(CURRENT.lock().unwrap().is_none());
    }
}
