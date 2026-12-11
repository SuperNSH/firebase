use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

use futures_util::future::{Either, LocalBoxFuture, Shared, select};
use nsh_core::prelude::{Spawned, timer, try_os};
use nsh_firebase_core::{FirebaseError, Subscription, error::TIMEOUT};

use crate::app_check::AppCheckToken;
use crate::provider::AppCheckProvider;

const PROVIDER_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    Native,
    Pure,
}

pub(crate) type TokenResult = Result<AppCheckToken, FirebaseError>;
pub(crate) type Choice = Shared<LocalBoxFuture<'static, Result<Route, FirebaseError>>>;
pub(crate) type Listener = Rc<dyn Fn(Result<&AppCheckToken, &FirebaseError>)>;

pub(crate) struct Activation {
    pub generation: u64,
    pub source: Option<AppCheckProvider>,
    pub route: Option<Choice>,
}

#[derive(Clone)]
pub(crate) struct Flight {
    pub forced: bool,
    pub token: Shared<LocalBoxFuture<'static, TokenResult>>,
}

#[derive(Clone, Copy)]
pub(crate) struct Throttle {
    pub failures: u32,
    pub until_ms: u64,
}

pub(crate) struct Listening {
    pub id: u64,
    pub heard: Option<String>,
    pub listener: Listener,
}

#[derive(Default)]
pub(crate) struct Local {
    pub activation: Option<Activation>,
    pub auto_refresh: Option<bool>,
    pub flight: Option<Flight>,
    pub refresher: Option<Spawned<()>>,
    pub failures: u32,
    pub throttle: Option<Throttle>,
    pub latest: Option<AppCheckToken>,
    pub listeners: Vec<Listening>,
    pub events: Option<Subscription>,
    pub disposer: Option<Subscription>,
    next: u64,
}

impl Local {
    pub(crate) fn next(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
}

thread_local! {
    static LOCALS: RefCell<HashMap<u64, Rc<RefCell<Local>>>> = RefCell::new(HashMap::new());
}

pub(crate) fn local(id: u64) -> Rc<RefCell<Local>> {
    LOCALS.with_borrow_mut(|locals| Rc::clone(locals.entry(id).or_default()))
}

pub(crate) fn forget(id: u64) {
    let gone = LOCALS.try_with(|locals| locals.borrow_mut().remove(&id));
    drop(gone);
}

pub(crate) async fn within<T>(
    what: &str,
    work: impl Future<Output = Result<T, FirebaseError>>,
) -> Result<T, FirebaseError> {
    if try_os().is_none() {
        return work.await;
    }
    let work = std::pin::pin!(work);
    let late = std::pin::pin!(timer(PROVIDER_TIMEOUT));
    match select(work, late).await {
        Either::Left((result, _)) => result,
        Either::Right(_) => Err(FirebaseError::new(
            TIMEOUT,
            format!("{what} timed out after {} ms", PROVIDER_TIMEOUT.as_millis()),
        )),
    }
}
