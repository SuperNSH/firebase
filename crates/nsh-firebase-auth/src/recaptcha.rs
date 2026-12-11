use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use futures_util::future::{Either, FutureExt, LocalBoxFuture, select};
use nsh_core::{
    element::{IntoElement, create_root},
    platform::Os,
    prelude::{Signal, Styled, cleanup, signal, timer, try_os, web_view, web_view_html, when},
};
use nsh_firebase_core::{
    FirebaseError,
    error::{CANCELLED, TIMEOUT, UNAVAILABLE},
    wire_gen::AuthRecaptchaArgs,
};
use serde_json::json;
use tokio::sync::oneshot;

use crate::{
    auth::Auth,
    error::{AUTH_DOMAIN_CONFIG_REQUIRED, CAPTCHA_CHECK_FAILED, INVALID_ARGUMENT},
    phone::ApplicationVerifier,
    web,
    wire::{missing, parse_reply, text_of},
};

const CHALLENGE_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Default)]
pub struct RecaptchaOptions {
    pub verifier_url: Option<String>,
    pub timeout: Option<Duration>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecaptchaChallenge {
    Page { url: String },
    Html { html: String, base_url: String },
}

#[derive(Clone)]
pub struct RecaptchaVerifier {
    state: Rc<State>,
}

struct State {
    auth: Auth,
    options: RecaptchaOptions,
    challenge: Signal<Option<RecaptchaChallenge>>,
    views: Cell<u32>,
    serial: Cell<u64>,
    waiting: RefCell<Option<Waiting>>,
}

struct Waiting {
    serial: u64,
    answer: oneshot::Sender<Result<String, FirebaseError>>,
}

struct Closer<'a> {
    state: &'a State,
    serial: u64,
}

impl Drop for Closer<'_> {
    fn drop(&mut self) {
        let current = self
            .state
            .waiting
            .borrow()
            .as_ref()
            .is_some_and(|waiting| waiting.serial == self.serial);
        if current {
            drop(self.state.close());
        }
    }
}

impl State {
    fn close(&self) -> Option<Waiting> {
        let waiting = self.waiting.take();
        self.challenge.set(None);
        waiting
    }

    fn answer(&self, result: Result<String, FirebaseError>) {
        if let Some(waiting) = self.close() {
            let _ = waiting.answer.send(result);
        }
    }
}

pub fn challenge_page(site_key: &str) -> String {
    let key = json!(site_key).to_string().replace('<', "\\u003c");
    format!(
        r#"<!doctype html><html><head><meta name="viewport" content="width=device-width">
<style>body{{margin:0;display:flex;justify-content:center;align-items:center;min-height:100vh}}</style>
<script>
const post = (message) => window.nsh.postMessage(JSON.stringify(message));
function ready() {{
  grecaptcha.render("challenge", {{
    sitekey: {key},
    callback: (token) => post({{ type: "token", token }}),
    "expired-callback": () => post({{ type: "expired" }}),
    "error-callback": () => post({{ type: "error" }}),
  }});
}}
</script>
<script src="https://www.google.com/recaptcha/api.js?onload=ready&render=explicit" onerror="post({{ type: 'error' }})" async></script>
</head><body><div id="challenge"></div></body></html>"#
    )
}

impl RecaptchaVerifier {
    pub fn new(auth: &Auth, options: RecaptchaOptions) -> Self {
        let (_, challenge) = create_root(|| signal(None::<RecaptchaChallenge>));
        Self {
            state: Rc::new(State {
                auth: auth.clone(),
                options,
                challenge,
                views: Cell::new(0),
                serial: Cell::new(0),
                waiting: RefCell::new(None),
            }),
        }
    }

    pub fn challenge(&self) -> Signal<Option<RecaptchaChallenge>> {
        self.state.challenge
    }

    pub async fn solve(&self) -> Result<String, FirebaseError> {
        let state = &self.state;
        if try_os() == Some(Os::Web) {
            let site_key = self.site_key().await?;
            let args = AuthRecaptchaArgs {
                site_key,
                ..AuthRecaptchaArgs::default()
            };
            return Ok(web::recaptcha(&args).await?.token);
        }
        let challenge = self.challenge_for().await?;
        if state.views.get() == 0 {
            return Err(FirebaseError::new(
                INVALID_ARGUMENT,
                "show a recaptcha_view for this verifier before using it",
            ));
        }
        self.cancel();
        let serial = state.serial.get() + 1;
        state.serial.set(serial);
        let (answer, answered) = oneshot::channel();
        state.waiting.replace(Some(Waiting { serial, answer }));
        let _closer = Closer { state, serial };
        state.challenge.set(Some(challenge));
        let timeout = state.options.timeout.unwrap_or(CHALLENGE_TIMEOUT);
        match select(answered, std::pin::pin!(timer(timeout))).await {
            Either::Left((result, _)) => result.unwrap_or_else(|_| Err(cancelled())),
            Either::Right(_) => Err(FirebaseError::new(
                TIMEOUT,
                format!("the reCAPTCHA timed out after {} ms", timeout.as_millis()),
            )),
        }
    }

    pub fn cancel(&self) {
        self.state.answer(Err(cancelled()));
    }

    pub fn receive(&self, data: &str) {
        let Ok(message) = parse_reply(data) else {
            return;
        };
        match text_of(&message, "type").as_deref() {
            Some("token") => match text_of(&message, "token") {
                Some(token) => self.state.answer(Ok(token)),
                None => self.state.answer(Err(unsolved())),
            },
            Some("expired" | "error") => self.state.answer(Err(unsolved())),
            _ => {}
        }
    }

    pub fn page_failed(&self, unavailable: bool) {
        self.state.answer(Err(if unavailable {
            FirebaseError::new(UNAVAILABLE, "this device shows no web view")
        } else {
            FirebaseError::new(CAPTCHA_CHECK_FAILED, "the reCAPTCHA page did not load")
        }));
    }

    async fn site_key(&self) -> Result<String, FirebaseError> {
        let reply = self.state.auth.get("v1", "recaptchaParams", &[]).await?;
        text_of(&reply, "recaptchaSiteKey").ok_or_else(|| missing("recaptchaSiteKey"))
    }

    async fn challenge_for(&self) -> Result<RecaptchaChallenge, FirebaseError> {
        if let Some(url) = &self.state.options.verifier_url {
            return Ok(RecaptchaChallenge::Page { url: url.clone() });
        }
        if try_os() == Some(Os::Windows) {
            return Err(FirebaseError::new(
                UNAVAILABLE,
                "a reCAPTCHA on Windows needs the verifier_url of an https page",
            ));
        }
        let domain = self.state.auth.custom_auth_domain().ok_or_else(|| {
            FirebaseError::new(
                AUTH_DOMAIN_CONFIG_REQUIRED,
                "a reCAPTCHA needs auth_domain in the app options",
            )
        })?;
        Ok(RecaptchaChallenge::Html {
            html: challenge_page(&self.site_key().await?),
            base_url: format!("https://{domain}/"),
        })
    }
}

impl ApplicationVerifier for RecaptchaVerifier {
    fn kind(&self) -> &str {
        "recaptcha"
    }

    fn verify(&self) -> LocalBoxFuture<'_, Result<String, FirebaseError>> {
        self.solve().boxed_local()
    }
}

fn cancelled() -> FirebaseError {
    FirebaseError::new(CANCELLED, "the reCAPTCHA was cancelled")
}

fn unsolved() -> FirebaseError {
    FirebaseError::new(CAPTCHA_CHECK_FAILED, "the reCAPTCHA was not solved")
}

pub fn recaptcha_view(verifier: &RecaptchaVerifier) -> impl IntoElement + use<> {
    let views = &verifier.state.views;
    views.set(views.get() + 1);
    let hidden = verifier.clone();
    cleanup(move || {
        let views = &hidden.state.views;
        views.set(views.get().saturating_sub(1));
        if views.get() == 0 {
            hidden.cancel();
        }
    });
    let challenge = verifier.challenge();
    let verifier = verifier.clone();
    when(
        move || challenge.get().is_some(),
        move || {
            let page = match challenge.get_untracked() {
                Some(RecaptchaChallenge::Page { url }) => web_view(url),
                Some(RecaptchaChallenge::Html { html, base_url }) => {
                    web_view_html(html, Some(&base_url))
                }
                None => web_view_html(String::new(), None),
            };
            let (solved, unavailable, failed) =
                (verifier.clone(), verifier.clone(), verifier.clone());
            page.flex_1()
                .on_message(move |data: &str| solved.receive(data))
                .on_unavailable(move |_: &str| unavailable.page_failed(true))
                .on_error(move |_: &str| failed.page_failed(false))
        },
    )
}
