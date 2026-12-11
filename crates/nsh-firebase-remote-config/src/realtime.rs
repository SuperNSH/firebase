use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use nsh_core::prelude::{Owner, spawn, timer, try_os};
use nsh_firebase_core::{
    FirebaseApp, FirebaseError, FirebaseService, SDK_VERSION, Subscription,
    error::{ACCESS_DENIED, APP_DELETED, UNAVAILABLE as CORE_UNAVAILABLE},
    random_bytes,
    stream::{Connection, StreamEvent, StreamRequest, StreamTransport},
};
use nsh_firebase_installations::get_installations;
use serde_json::{Value as JsonValue, json};
use tokio::sync::{Mutex, oneshot};

use crate::{
    client::RemoteConfig,
    codes::{MESSAGE_INVALID, NOT_FETCHED, STREAM_ERROR, UNAVAILABLE},
    native::{NativeRemoteConfig, is_not_native},
    rest::{google_headers, namespace_url},
    state::{Backoff, changed_keys},
    validate::value_string,
};

const CONNECT_ATTEMPTS: u32 = 8;
const FETCH_ATTEMPTS: u32 = 3;
const RECONNECT: Duration = Duration::from_secs(1);
const BACKOFF_INTERVAL_MS: f64 = 60_000.0;
const RETRYABLE_STATUSES: [u16; 5] = [408, 429, 502, 503, 504];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigUpdate {
    keys: BTreeSet<String>,
}

impl ConfigUpdate {
    pub fn updated_keys(&self) -> &BTreeSet<String> {
        &self.keys
    }
}

#[derive(Clone)]
pub struct ConfigUpdateObserver {
    next: Rc<dyn Fn(&ConfigUpdate)>,
    error: Rc<dyn Fn(&FirebaseError)>,
}

impl ConfigUpdateObserver {
    pub fn new(
        next: impl Fn(&ConfigUpdate) + 'static,
        error: impl Fn(&FirebaseError) + 'static,
    ) -> Self {
        Self {
            next: Rc::new(next),
            error: Rc::new(error),
        }
    }
}

pub(crate) struct Updates {
    pub app: Arc<FirebaseApp>,
    pub pure: Arc<RemoteConfig>,
    pub native: Option<Rc<NativeRemoteConfig>>,
    pub transport: Arc<dyn StreamTransport>,
    observers: RefCell<Vec<(u64, ConfigUpdateObserver)>>,
    next_id: Cell<u64>,
    run: RefCell<Option<(u64, oneshot::Sender<()>)>>,
    turn: Mutex<()>,
}

impl Updates {
    pub(crate) fn new(
        app: Arc<FirebaseApp>,
        pure: Arc<RemoteConfig>,
        native: Option<Rc<NativeRemoteConfig>>,
        transport: Arc<dyn StreamTransport>,
    ) -> Rc<Self> {
        Rc::new(Self {
            app,
            pure,
            native,
            transport,
            observers: RefCell::default(),
            next_id: Cell::new(0),
            run: RefCell::default(),
            turn: Mutex::new(()),
        })
    }

    pub(crate) fn add(self: &Rc<Self>, observer: ConfigUpdateObserver) -> Subscription {
        if try_os().is_none() {
            (observer.error)(&FirebaseError::new(
                CORE_UNAVAILABLE,
                "updates arrive only in a running app",
            ));
            return Subscription::none();
        }
        let id = self.take_id();
        self.observers.borrow_mut().push((id, observer));
        if self.run.borrow().is_none() {
            self.start();
        }
        let updates = Rc::downgrade(self);
        Subscription::new(move || {
            if let Some(updates) = updates.upgrade() {
                updates
                    .observers
                    .borrow_mut()
                    .retain(|(known, _)| *known != id);
                if updates.observers.borrow().is_empty() {
                    updates.stop();
                }
            }
        })
    }

    pub(crate) fn close(&self) {
        self.observers.borrow_mut().clear();
        self.stop();
    }

    fn take_id(&self) -> u64 {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        id
    }

    fn stop(&self) {
        drop(self.run.take());
    }

    fn start(self: &Rc<Self>) {
        let id = self.take_id();
        let (stop, stopped) = oneshot::channel();
        self.run.replace(Some((id, stop)));
        let updates = Rc::clone(self);
        Owner::detached().run(|| {
            spawn(async move {
                let result = updates.follow(stopped).await;
                let is_current = matches!(&*updates.run.borrow(), Some((run, _)) if *run == id);
                if is_current {
                    updates.stop();
                    if let Err(error) = result {
                        updates.fail(&error);
                    }
                }
            });
        });
    }

    async fn follow(
        self: &Rc<Self>,
        mut stopped: oneshot::Receiver<()>,
    ) -> Result<(), FirebaseError> {
        let _turn = self.turn.lock().await;
        if let Some(native) = &self.native {
            let heard = self.hear(native);
            match native.start_updates().await {
                Err(error) if is_not_native(&error) => drop(heard),
                Err(error) => return Err(error),
                Ok(()) => {
                    let _ = stopped.await;
                    drop(heard);
                    if let Err(error) = native.stop_updates().await {
                        self.pure
                            .debug(&format!("stopUpdates failed: {}", error.code));
                    }
                    return Ok(());
                }
            }
            if host_owns(native).await {
                return Err(not_answered());
            }
        }
        tokio::select! {
            biased;
            _ = &mut stopped => Ok(()),
            result = self.listen() => result,
        }
    }

    fn hear(self: &Rc<Self>, native: &NativeRemoteConfig) -> Subscription {
        let (updates, failures) = (Rc::downgrade(self), Rc::downgrade(self));
        native.hear(
            move |keys| {
                if let Some(updates) = updates.upgrade() {
                    updates.publish(keys.into_iter().collect());
                }
            },
            move |error| {
                if let Some(updates) = failures.upgrade() {
                    updates.fail(&error);
                }
            },
        )
    }

    fn all(&self) -> Vec<ConfigUpdateObserver> {
        let observers = self.observers.borrow();
        observers.iter().map(|(_, known)| known.clone()).collect()
    }

    fn publish(&self, keys: BTreeSet<String>) {
        let update = ConfigUpdate { keys };
        for observer in self.all() {
            (observer.next)(&update);
        }
    }

    fn fail(&self, error: &FirebaseError) {
        for observer in self.all() {
            (observer.error)(error);
        }
    }

    async fn listen(&self) -> Result<(), FirebaseError> {
        let mut attempts = CONNECT_ATTEMPTS;
        loop {
            let end_ms = self
                .pure
                .state()
                .realtime
                .map_or(0, |backoff| backoff.end_ms);
            let wait = end_ms.saturating_sub(self.pure.now_ms());
            if wait > 0 {
                timer(Duration::from_millis(wait)).await;
            }
            if self.connect().await? {
                attempts = CONNECT_ATTEMPTS;
                timer(RECONNECT).await;
                continue;
            }
            attempts -= 1;
            if attempts == 0 {
                return Err(stream_error("the update stream could not connect"));
            }
            let failures = self.pure.state().realtime.map_or(0, |known| known.failures);
            let message = format!("the update stream failed to connect {} times", failures + 1);
            self.pure.debug(&message);
            let now_ms = self.pure.now_ms();
            let backoff = Backoff::after(failures, BACKOFF_INTERVAL_MS, now_ms);
            self.pure.set_realtime_backoff(Some(backoff));
        }
    }

    async fn connect(&self) -> Result<bool, FirebaseError> {
        let mut connection = match self.open().await {
            Ok(connection) => connection,
            Err(error) if error.code == ACCESS_DENIED || error.code == APP_DELETED => {
                return Err(stream_error(&error.message));
            }
            Err(_) => return Ok(false),
        };
        match connection.next().await {
            Some(StreamEvent::Opened { status }) if RETRYABLE_STATUSES.contains(&status) => {
                return Ok(false);
            }
            Some(StreamEvent::Opened { status }) if !(200..300).contains(&status) => {
                let message = format!("the update stream was refused with HTTP status {status}");
                return Err(stream_error(&message));
            }
            Some(StreamEvent::Opened { .. }) => {}
            _ => return Ok(false),
        }
        self.pure.set_realtime_backoff(None);
        self.read(connection).await?;
        Ok(true)
    }

    async fn open(&self) -> Result<Connection, FirebaseError> {
        let installations = get_installations(&self.app);
        let id = installations.get_id().await?;
        let token = installations.get_token(false).await?;
        let state = self.pure.state();
        let namespace = self.pure.namespace();
        let verb = "streamFetchInvalidations";
        let service = FirebaseService::RemoteConfigRealtime;
        let options = &self.app.options;
        let body = json!({
            "project": options.project_id,
            "namespace": namespace,
            "lastKnownVersionNumber": self.known_version(),
            "appId": options.app_id,
            "sdkVersion": SDK_VERSION,
            "appInstanceId": id,
        });
        let url = namespace_url(&self.app, service, namespace, verb);
        let mut request = StreamRequest::new("POST", &url).body(body.to_string());
        request.headers = google_headers(&self.app).await?;
        let e_tag = state.active_etag.as_deref().unwrap_or("*");
        let request = request
            .header("X-Goog-Api-Key", &options.api_key)
            .header("X-Goog-Firebase-Installations-Auth", &token)
            .header("If-None-Match", e_tag);
        Ok(self.transport.http(request))
    }

    fn known_version(&self) -> u64 {
        let state = self.pure.state();
        let fetched = state.fetched.map(|fetched| fetched.template_version);
        fetched.unwrap_or(state.active_version)
    }

    async fn read(&self, mut connection: Connection) -> Result<(), FirebaseError> {
        let mut buffer = Vec::new();
        while let Some(event) = connection.next().await {
            if let StreamEvent::Chunk(bytes) = event {
                buffer.extend(bytes);
                for message in take_messages(&mut buffer) {
                    self.handle(&message).await?;
                }
            }
        }
        Ok(())
    }

    async fn handle(&self, text: &str) -> Result<(), FirebaseError> {
        let Ok(message) = serde_json::from_str::<JsonValue>(text) else {
            let message = "an update message is not JSON";
            self.fail(&FirebaseError::new(MESSAGE_INVALID, message));
            return Ok(());
        };
        if message["featureDisabled"] == true {
            return Err(FirebaseError::new(
                UNAVAILABLE,
                "the Remote Config update service is unavailable",
            ));
        }
        let number = |name: &str| value_string(&message[name]).parse::<u64>().unwrap_or(0);
        let version = number("latestTemplateVersionNumber");
        if version > self.known_version() {
            self.fetch_version(version).await;
        }
        let retry_seconds = number("retryIntervalSeconds");
        if retry_seconds > 0 {
            let wait_ms = retry_seconds.saturating_mul(1000);
            self.pure.set_realtime_backoff(Some(Backoff {
                end_ms: self.pure.now_ms().saturating_add(wait_ms),
                failures: 0,
            }));
        }
        Ok(())
    }

    async fn fetch_version(&self, version: u64) {
        for _ in 0..FETCH_ATTEMPTS {
            let mut random = [0];
            random_bytes(&mut random);
            timer(Duration::from_secs(u64::from(random[0] % 4))).await;
            let before = self.pure.state().fetched;
            let response = match self.pure.refresh(Duration::ZERO).await {
                Ok(response) => response,
                Err(error) => {
                    let message = format!("the update was not fetched: {}", error.code);
                    self.fail(&FirebaseError::new(NOT_FETCHED, message));
                    return;
                }
            };
            if response.config.is_none() {
                return;
            }
            if response.template_version < version {
                continue;
            }
            let active = self.pure.state().active.unwrap_or_default();
            let keys = changed_keys(&active, before.as_ref(), &response);
            if !keys.is_empty() {
                self.publish(keys);
            }
            return;
        }
        let message = "the service has not published the updated template yet";
        self.fail(&FirebaseError::new(NOT_FETCHED, message));
    }
}

pub(crate) async fn host_owns(native: &NativeRemoteConfig) -> bool {
    match native.get_defaults().await {
        Ok(_) => true,
        Err(error) => !is_not_native(&error),
    }
}

pub(crate) fn not_answered() -> FirebaseError {
    FirebaseError::new(
        CORE_UNAVAILABLE,
        "this host's Remote Config does not answer that call",
    )
}

fn stream_error(message: &str) -> FirebaseError {
    FirebaseError::new(STREAM_ERROR, message)
}

fn take_messages(buffer: &mut Vec<u8>) -> Vec<String> {
    let mut messages = Vec::new();
    let mut taken = 0;
    while let Some(start) = find(buffer, taken, b'{') {
        let Some(end) = find(buffer, start, b'}') else {
            buffer.drain(..start);
            return messages;
        };
        messages.push(String::from_utf8_lossy(&buffer[start..=end]).into_owned());
        taken = end + 1;
    }
    buffer.clear();
    messages
}

fn find(buffer: &[u8], from: usize, byte: u8) -> Option<usize> {
    let offset = buffer[from..].iter().position(|known| *known == byte)?;
    Some(from + offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_taken_whole_from_any_split() {
        let mut buffer = b"[{\"a\":1}\r\n,{\"b\"".to_vec();
        assert_eq!(take_messages(&mut buffer), ["{\"a\":1}"]);
        buffer.extend(b":2}");
        assert_eq!(take_messages(&mut buffer), ["{\"b\":2}"]);
        assert!(buffer.is_empty());
    }
}
