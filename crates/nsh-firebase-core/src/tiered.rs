use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::future::{BoxFuture, FutureExt, Shared, join_all};
use nsh_core::{
    host_channel::{HostCallOptions, HostError},
    platform::Os,
    prelude::{host_call_with, host_post, on_host_event, spawn, try_os},
};
use serde_json::Value as JsonValue;
use tokio::sync::oneshot;

use crate::{
    app::{DEFAULT_APP, FirebaseApp, get_apps},
    error::{ACCESS_DENIED, FirebaseError, HOST_ERROR, TIMEOUT, UNAVAILABLE},
    host::{FirebaseHost, HostCallFuture, HostListener},
    logging::{LogLevel, log},
    subscription::Subscription,
    sync::lock,
    wire::{Capabilities, WireCall, call, within},
    wire_gen::{
        CALLS, ConfigureOptions, CoreCapabilities, CoreConfigure, CoreConfigureArgs,
        CoreSetAutomaticDataCollectionEnabled, CoreSetAutomaticDataCollectionEnabledArgs, PROTOCOL,
    },
};

#[derive(Clone)]
enum Probe {
    None,
    Legacy,
    Listed(Box<Capabilities>),
}

struct Installed {
    host: Arc<dyn FirebaseHost>,
    configurations: Configurations,
}

type Attempt = Shared<BoxFuture<'static, bool>>;

#[derive(Default)]
struct Configurations(Mutex<HashMap<u64, Attempt>>);

impl Configurations {
    async fn settle(&self, start: impl Fn(Arc<FirebaseApp>) -> Attempt) {
        let attempts: Vec<Attempt> = get_apps()
            .into_iter()
            .map(|app| self.attempt(app, &start))
            .collect();
        join_all(attempts).await;
    }

    fn attempt(
        &self,
        app: Arc<FirebaseApp>,
        start: impl Fn(Arc<FirebaseApp>) -> Attempt,
    ) -> Attempt {
        let id = app.id();
        let known = lock(&self.0).get(&id).cloned();
        if let Some(known) = known
            && known.clone().now_or_never() != Some(false)
        {
            return known;
        }
        let attempt = start(app);
        lock(&self.0).insert(id, attempt.clone());
        attempt
    }
}

struct Heard {
    event: String,
    listener: HostListener,
    native: Subscription,
}

thread_local! {
    static EMBEDDED: Rc<Configurations> = Rc::default();
    static PROBE: RefCell<Option<Probe>> = const { RefCell::new(None) };
    static HEARD: RefCell<BTreeMap<u64, Heard>> = const { RefCell::new(BTreeMap::new()) };
    static NEXT_HEARD: Cell<u64> = const { Cell::new(0) };
    static REFUSED: RefCell<HashSet<&'static str>> = RefCell::new(HashSet::new());
}

static INSTALLED: Mutex<Option<Arc<Installed>>> = Mutex::new(None);

pub fn set_default_host(host: Option<Arc<dyn FirebaseHost>>) {
    *lock(&INSTALLED) = host.map(|host| {
        Arc::new(Installed {
            host,
            configurations: Configurations::default(),
        })
    });
    listen_again();
    configure_installed();
}

pub(crate) fn configure_installed() {
    if try_os().is_none() {
        return;
    }
    if let Some(installed) = installed() {
        spawn(async move { configure(&installed).await });
    }
}

fn native_listen(event: &str, listener: &HostListener) -> Subscription {
    installed().map_or_else(Subscription::none, |installed| {
        installed.host.on(event, Rc::clone(listener))
    })
}

fn listen_again() {
    let heard: Vec<(u64, String, HostListener)> = HEARD.with_borrow(|heard| {
        heard
            .iter()
            .map(|(id, heard)| (*id, heard.event.clone(), Rc::clone(&heard.listener)))
            .collect()
    });
    for (id, event, listener) in heard {
        let native = native_listen(&event, &listener);
        let replaced = HEARD.with_borrow_mut(|heard| match heard.get_mut(&id) {
            Some(heard) => std::mem::replace(&mut heard.native, native),
            None => native,
        });
        drop(replaced);
    }
}

pub async fn is_native_supported(name: &str) -> bool {
    if installed_for(name).is_some() {
        return true;
    }
    if try_os().is_none() {
        return false;
    }
    match probe().await {
        Probe::Legacy => true,
        Probe::Listed(capabilities) => capabilities.lists(name),
        Probe::None => false,
    }
}

fn is_legacy(name: &str) -> bool {
    installed_for(name).is_none() && PROBE.with_borrow(|probe| matches!(probe, Some(Probe::Legacy)))
}

pub async fn call_or<C: WireCall, F>(
    args: &C::Args,
    pure: impl FnOnce() -> F,
) -> Result<C::Reply, FirebaseError>
where
    F: Future<Output = Result<C::Reply, FirebaseError>>,
{
    let supported = is_native_supported(C::NAME).await;
    let legacy = is_legacy(C::NAME);
    if !supported || (legacy && REFUSED.with_borrow(|refused| refused.contains(C::NAME))) {
        return pure().await;
    }
    match call::<C>(&TieredHost, args).await {
        Err(error) if legacy && refused_by_legacy_host(&error) => {
            REFUSED.with_borrow_mut(|refused| refused.insert(C::NAME));
            pure().await
        }
        result => result,
    }
}

fn refused_by_legacy_host(error: &FirebaseError) -> bool {
    error.code == ACCESS_DENIED
        || (error.code == HOST_ERROR && error.message.contains("handles no "))
}

pub fn default_host() -> Arc<dyn FirebaseHost> {
    Arc::new(TieredHost)
}

fn installed() -> Option<Arc<Installed>> {
    lock(&INSTALLED).clone()
}

fn installed_for(name: &str) -> Option<Arc<Installed>> {
    installed().filter(|installed| {
        installed
            .host
            .capabilities()
            .is_some_and(|capabilities| capabilities.lists(name))
    })
}

pub(crate) fn known_capabilities() -> Option<Capabilities> {
    if let Some(capabilities) = installed().and_then(|installed| installed.host.capabilities()) {
        return Some(capabilities);
    }
    match PROBE.with_borrow(Clone::clone) {
        Some(Probe::Listed(capabilities)) => Some(*capabilities),
        _ => None,
    }
}

pub(crate) async fn settled_capabilities() -> Option<Capabilities> {
    let has_app_host = try_os().is_some_and(|os| os != Os::Web);
    if known_capabilities().is_none() && has_app_host {
        probe().await;
    }
    known_capabilities()
}

struct TieredHost;

impl FirebaseHost for TieredHost {
    fn available(&self) -> bool {
        installed().is_some_and(|installed| installed.host.available())
            || PROBE.with_borrow(|probe| matches!(probe, Some(Probe::Legacy | Probe::Listed(_))))
    }

    fn call(&self, name: &str, args: JsonValue) -> HostCallFuture {
        let name = name.to_owned();
        if let Some(installed) = installed_for(&name) {
            return Box::pin(async move {
                configure(&installed).await;
                installed.host.call(&name, args).await
            });
        }
        if try_os().is_none() {
            return Box::pin(std::future::ready(Err(unavailable(&name))));
        }
        let (answer, reply) = oneshot::channel();
        spawn(async move {
            let result = match embedding_route(&name).await {
                Ok(()) => embedding_call(&name, args).await,
                Err(error) => Err(error),
            };
            let _ = answer.send(result);
        });
        Box::pin(async move {
            reply.await.unwrap_or_else(|_| {
                Err(FirebaseError::new(
                    HOST_ERROR,
                    "the app stopped before the host answered",
                ))
            })
        })
    }

    fn post(&self, name: &str, args: JsonValue) -> Result<(), FirebaseError> {
        let installed = installed_for(name);
        if try_os().is_none() {
            return installed.map_or_else(
                || Err(unavailable(name)),
                |installed| installed.host.post(name, args),
            );
        }
        let name = name.to_owned();
        spawn(async move {
            let posted = match installed {
                Some(installed) => {
                    configure(&installed).await;
                    installed.host.post(&name, args)
                }
                None => embedding_route(&name).await.map(|()| host_post(name, args)),
            };
            if let Err(error) = posted {
                log(LogLevel::Debug, "firebase", &error.to_string());
            }
        });
        Ok(())
    }

    fn on(&self, event: &str, listener: HostListener) -> Subscription {
        let id = NEXT_HEARD.get();
        NEXT_HEARD.set(id + 1);
        let heard = Heard {
            event: event.to_owned(),
            listener: Rc::clone(&listener),
            native: native_listen(event, &listener),
        };
        HEARD.with_borrow_mut(|all| all.insert(id, heard));
        let alive = Rc::new(RefCell::new(Some(listener)));
        if try_os().is_some() {
            let heard = Rc::clone(&alive);
            on_host_event(event, move |payload| {
                let listener = heard.borrow().clone();
                if let Some(listener) = listener {
                    listener(payload);
                }
            });
        }
        Subscription::new(move || {
            alive.replace(None);
            let heard = HEARD.try_with(|all| all.borrow_mut().remove(&id));
            drop(heard);
        })
    }

    fn capabilities(&self) -> Option<Capabilities> {
        known_capabilities()
    }
}

fn unavailable(name: &str) -> FirebaseError {
    FirebaseError::from_host_code(
        "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
        format!("no native module or host answers `{name}`"),
    )
}

fn from_host_error(error: &HostError) -> FirebaseError {
    match error.code() {
        Some(code) => FirebaseError::from_host_code(code, error.to_string()),
        None => FirebaseError::new(crate::error::INVALID_ARGUMENT, error.to_string()),
    }
}

async fn embedding_call(name: &str, args: JsonValue) -> Result<JsonValue, FirebaseError> {
    let timeout = CALLS
        .iter()
        .find(|(call, _)| *call == name)
        .map_or(HostCallOptions::default(), |(_, timeout)| {
            HostCallOptions::default().timeout(Duration::from_millis(*timeout))
        });
    host_call_with(name, args, timeout)
        .await
        .map_err(|error| from_host_error(&error))
}

async fn embedding_route(name: &str) -> Result<(), FirebaseError> {
    match probe().await {
        Probe::Legacy => Ok(()),
        Probe::Listed(capabilities) if capabilities.lists(name) => {
            if !capabilities.configured && name != CoreConfigure::NAME {
                configure_embedding().await;
            }
            Ok(())
        }
        Probe::Listed(_) | Probe::None => Err(unavailable(name)),
    }
}

async fn probe() -> Probe {
    if let Some(known) = PROBE.with_borrow(Clone::clone) {
        return known;
    }
    let answer = embedding_call(
        CoreCapabilities::NAME,
        JsonValue::Object(Default::default()),
    )
    .await;
    let found = match answer {
        Ok(reply) => serde_json::from_value::<Capabilities>(reply)
            .ok()
            .filter(|capabilities| capabilities.protocol == PROTOCOL)
            .map_or(Probe::Legacy, |capabilities| {
                Probe::Listed(Box::new(capabilities))
            }),
        Err(error) if error.code == UNAVAILABLE || error.code == TIMEOUT => Probe::None,
        Err(_) if try_os() == Some(Os::Web) => Probe::None,
        Err(_) => Probe::Legacy,
    };
    PROBE.set(Some(found.clone()));
    found
}

fn app_name(app: &FirebaseApp) -> Option<String> {
    (app.name != DEFAULT_APP).then(|| app.name.clone())
}

fn configure_args(app: &FirebaseApp) -> Result<JsonValue, FirebaseError> {
    let options = &app.options;
    let client_id = if cfg!(target_os = "android") {
        &options.android_client_id
    } else {
        &options.ios_client_id
    };
    serde_json::to_value(CoreConfigureArgs {
        app: app_name(app),
        options: ConfigureOptions {
            api_key: options.api_key.clone(),
            app_id: options.app_id.clone(),
            project_id: options.project_id.clone(),
            messaging_sender_id: options.messaging_sender_id.clone(),
            storage_bucket: options.storage_bucket.clone(),
            database_url: options.database_url.clone(),
            measurement_id: options.measurement_id.clone(),
            client_id: client_id.clone(),
            bundle_id: options.ios_bundle_id.clone(),
            app_group_id: options.app_group_id.clone(),
        },
    })
    .map_err(|_| FirebaseError::new(HOST_ERROR, "the options are not JSON"))
}

fn collection_args(app: &FirebaseApp) -> Result<JsonValue, FirebaseError> {
    serde_json::to_value(CoreSetAutomaticDataCollectionEnabledArgs {
        app: app_name(app),
        enabled: app.automatic_data_collection_enabled(),
    })
    .map_err(|_| FirebaseError::new(HOST_ERROR, "the collection flag is not JSON"))
}

pub(crate) fn post_data_collection(app: &FirebaseApp) {
    let name = CoreSetAutomaticDataCollectionEnabled::NAME;
    let posted = collection_args(app).and_then(|args| default_host().post(name, args));
    if let Err(error) = posted {
        log(LogLevel::Debug, "firebase", &error.to_string());
    }
}

async fn configure(installed: &Installed) {
    let lists_products = installed
        .host
        .capabilities()
        .is_some_and(|capabilities| !capabilities.products.is_empty());
    if !lists_products {
        return;
    }
    let start = |app| {
        let host = Arc::clone(&installed.host);
        let work = configure_app(app, move |name, args| host.call(name, args));
        if try_os().is_some() {
            on_the_engine(work)
        } else {
            async move {
                report(work.await);
                true
            }
            .boxed()
            .shared()
        }
    };
    installed.configurations.settle(start).await;
}

async fn configure_embedding() {
    let configurations = EMBEDDED.with(Rc::clone);
    let start = |app| on_the_engine(configure_app(app, embedding_call));
    configurations.settle(start).await;
}

async fn configure_app<F>(
    app: Arc<FirebaseApp>,
    call: impl Fn(&'static str, JsonValue) -> F,
) -> Result<(), FirebaseError>
where
    F: Future<Output = Result<JsonValue, FirebaseError>>,
{
    call(CoreConfigure::NAME, configure_args(&app)?).await?;
    if !app.automatic_data_collection_enabled() {
        let name = CoreSetAutomaticDataCollectionEnabled::NAME;
        call(name, collection_args(&app)?).await?;
    }
    Ok(())
}

fn on_the_engine(work: impl Future<Output = Result<(), FirebaseError>> + 'static) -> Attempt {
    let (done, finished) = oneshot::channel();
    spawn(async move {
        let timeout = Duration::from_millis(CoreConfigure::TIMEOUT_MS);
        report(within(CoreConfigure::NAME, timeout, work).await);
        let _ = done.send(());
    });
    finished.map(|finished| finished.is_ok()).boxed().shared()
}

fn report(result: Result<(), FirebaseError>) {
    if let Err(error) = result {
        let message = format!("native Firebase was not configured: {}", error.code);
        log(LogLevel::Error, "firebase", &message);
    }
}
