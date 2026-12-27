use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use futures_util::future::{FutureExt, LocalBoxFuture, Shared};

use crate::{error::FirebaseError, subscription::Subscription, wire::within};

const TOKEN_TIMEOUT: Duration = Duration::from_secs(30);

pub type TokenResult = Result<Option<String>, FirebaseError>;
pub type TokenFuture = LocalBoxFuture<'static, TokenResult>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AppCheckTokenRequest {
    pub force_refresh: bool,
    pub limited_use: bool,
}

type AuthTokenProvider = Rc<dyn Fn(bool) -> TokenFuture>;
type AppCheckTokenProvider = Rc<dyn Fn(AppCheckTokenRequest) -> TokenFuture>;
type AuthTokenListener = Rc<dyn Fn(Option<&str>)>;

#[derive(Clone)]
struct Flight {
    id: u64,
    forced: bool,
    token: Shared<TokenFuture>,
}

fn bounded(token: TokenFuture) -> TokenFuture {
    within("the token provider", TOKEN_TIMEOUT, token).boxed_local()
}

#[derive(Default)]
struct SharedToken {
    flight: RefCell<Option<Flight>>,
    next_id: Cell<u64>,
}

impl SharedToken {
    async fn get(&self, forced: bool, fetch: impl FnOnce() -> TokenFuture) -> TokenResult {
        let current = self
            .flight
            .borrow()
            .clone()
            .filter(|flight| flight.forced || !forced);
        let flight = current.unwrap_or_else(|| {
            let id = self.next_id.get() + 1;
            self.next_id.set(id);
            let flight = Flight {
                id,
                forced,
                token: bounded(fetch()).shared(),
            };
            self.flight.replace(Some(flight.clone()));
            flight
        });
        let token = flight.token.await;
        self.flight
            .replace_with(|slot| slot.take().filter(|now| now.id != flight.id));
        token
    }

    fn clear(&self) {
        self.flight.replace(None);
    }
}

#[derive(Default)]
pub(crate) struct TokenHub {
    auth_provider: RefCell<Option<AuthTokenProvider>>,
    app_check_provider: RefCell<Option<AppCheckTokenProvider>>,
    auth: SharedToken,
    app_check: SharedToken,
    listeners: RefCell<Vec<(u64, AuthTokenListener)>>,
    next_listener: Cell<u64>,
    announced: RefCell<Option<Option<String>>>,
}

impl TokenHub {
    pub(crate) fn set_auth_provider(&self, provider: Option<AuthTokenProvider>) {
        self.auth_provider.replace(provider);
        self.announced.replace(None);
        self.auth.clear();
    }

    pub(crate) fn set_app_check_provider(&self, provider: Option<AppCheckTokenProvider>) {
        self.app_check_provider.replace(provider);
        self.app_check.clear();
    }

    pub(crate) async fn auth_token(&self, force_refresh: bool) -> TokenResult {
        let provider = self.auth_provider.borrow().clone();
        match provider {
            None => Ok(None),
            Some(provider) => {
                self.auth
                    .get(force_refresh, move || provider(force_refresh))
                    .await
            }
        }
    }

    pub(crate) async fn app_check_token(&self, request: AppCheckTokenRequest) -> TokenResult {
        let provider = self.app_check_provider.borrow().clone();
        match provider {
            None => Ok(None),
            Some(provider) if request.limited_use => bounded(provider(request)).await,
            Some(provider) => {
                self.app_check
                    .get(request.force_refresh, move || provider(request))
                    .await
            }
        }
    }

    pub(crate) fn on_auth_token_changed(
        self: &Rc<Self>,
        listener: AuthTokenListener,
    ) -> Subscription {
        let id = self.next_listener.get() + 1;
        self.next_listener.set(id);
        self.listeners.borrow_mut().push((id, listener));
        let hub = Rc::downgrade(self);
        Subscription::new(move || {
            if let Some(hub) = hub.upgrade() {
                hub.listeners.borrow_mut().retain(|(known, _)| *known != id);
            }
        })
    }

    pub(crate) fn announced(&self) -> Option<Option<String>> {
        self.announced.borrow().clone()
    }

    pub(crate) fn auth_token_changed(&self, token: Option<&str>) {
        self.announced.replace(Some(token.map(str::to_owned)));
        self.auth.clear();
        let listeners = self.listeners.borrow().clone();
        for (_, listener) in listeners {
            listener(token);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Semaphore;

    fn counted(calls: &Rc<Cell<u32>>, gate: &Rc<Semaphore>) -> AuthTokenProvider {
        let calls = Rc::clone(calls);
        let gate = Rc::clone(gate);
        Rc::new(move |forced| {
            calls.set(calls.get() + 1);
            let token = format!("token-{}-{forced}", calls.get());
            let gate = Rc::clone(&gate);
            async move {
                drop(gate.acquire().await);
                Ok(Some(token))
            }
            .boxed_local()
        })
    }

    #[tokio::test]
    async fn callers_share_one_refresh_in_flight() {
        let hub = TokenHub::default();
        let calls = Rc::new(Cell::new(0));
        let gate = Rc::new(Semaphore::new(0));
        hub.set_auth_provider(Some(counted(&calls, &gate)));
        let (first, second, third, ()) = tokio::join!(
            hub.auth_token(true),
            hub.auth_token(true),
            hub.auth_token(false),
            async { gate.add_permits(1) }
        );
        assert_eq!(first.unwrap().as_deref(), Some("token-1-true"));
        assert_eq!(second.unwrap().as_deref(), Some("token-1-true"));
        assert_eq!(third.unwrap().as_deref(), Some("token-1-true"));
        assert_eq!(calls.get(), 1);
        assert_eq!(
            hub.auth_token(false).await.unwrap().as_deref(),
            Some("token-2-false")
        );
    }

    #[tokio::test]
    async fn a_forced_refresh_never_joins_an_ordinary_one() {
        let hub = TokenHub::default();
        let calls = Rc::new(Cell::new(0));
        let gate = Rc::new(Semaphore::new(0));
        hub.set_auth_provider(Some(counted(&calls, &gate)));
        let (plain, forced, ()) =
            tokio::join!(hub.auth_token(false), hub.auth_token(true), async {
                gate.add_permits(1);
            });
        assert_eq!(plain.unwrap().as_deref(), Some("token-1-false"));
        assert_eq!(forced.unwrap().as_deref(), Some("token-2-true"));
    }

    #[tokio::test]
    async fn a_changed_token_ends_the_refresh_in_flight() {
        let hub = TokenHub::default();
        let calls = Rc::new(Cell::new(0));
        let gate = Rc::new(Semaphore::new(0));
        hub.set_auth_provider(Some(counted(&calls, &gate)));
        let (before, after, ()) = tokio::join!(
            hub.auth_token(false),
            async {
                hub.auth_token_changed(None);
                hub.auth_token(false).await
            },
            async { gate.add_permits(1) }
        );
        assert_eq!(before.unwrap().as_deref(), Some("token-1-false"));
        assert_eq!(after.unwrap().as_deref(), Some("token-2-false"));
    }

    #[tokio::test]
    async fn without_a_provider_there_is_no_token() {
        let hub = TokenHub::default();
        assert_eq!(hub.auth_token(true).await, Ok(None));
        assert_eq!(
            hub.app_check_token(AppCheckTokenRequest::default()).await,
            Ok(None)
        );
    }
}
