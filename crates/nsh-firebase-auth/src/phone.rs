use std::{cell::RefCell, rc::Rc, time::Duration};

use futures_util::future::{Either, LocalBoxFuture, select};
use nsh_core::{
    platform::Os,
    prelude::{timer, try_os},
};
use nsh_firebase_core::{
    FirebaseError, Subscription, default_host,
    wire_gen::{
        AuthCodeAutoRetrievalTimeoutEvent, AuthCodeAutoRetrievedEvent, AuthVerifyPhoneArgs,
    },
};
use serde_json::{Value as JsonValue, json};
use tokio::sync::oneshot;

use crate::{
    auth::{Auth, AuthUser, UserCredential},
    constants::PhoneAuthState,
    credentials::{AuthCredential, ExchangeMode, PhoneAuthCredential},
    error::{MISSING_APP_CREDENTIAL, MISSING_PHONE_NUMBER},
    mfa::MultiFactorSession,
    native,
    providers::PhoneAuthProvider,
    wire::{missing, text_of},
};

const AUTO_RETRIEVAL: Duration = Duration::from_secs(20);

pub trait ApplicationVerifier {
    fn kind(&self) -> &str;
    fn verify(&self) -> LocalBoxFuture<'_, Result<String, FirebaseError>>;
}

type Verifier<'a> = Option<&'a dyn ApplicationVerifier>;

#[derive(Debug, Clone, Default)]
pub struct VerifyPhoneOptions {
    pub timeout: Option<Duration>,
    pub force_resend: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PhoneAuthSnapshot {
    pub state: PhoneAuthState,
    pub verification_id: String,
    pub code: Option<String>,
    pub error: Option<FirebaseError>,
}

impl std::fmt::Debug for PhoneAuthSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoneAuthSnapshot")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl PhoneAuthSnapshot {
    fn new(state: PhoneAuthState, verification_id: &str, code: Option<String>) -> Self {
        Self {
            state,
            verification_id: verification_id.to_owned(),
            code,
            error: None,
        }
    }
}

enum Purpose {
    SignIn,
    Link(Box<AuthUser>),
    Reauthenticate(Box<AuthUser>),
}

pub struct ConfirmationResult {
    pub verification_id: String,
    auth: Auth,
    purpose: Purpose,
}

impl std::fmt::Debug for ConfirmationResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmationResult").finish_non_exhaustive()
    }
}

impl ConfirmationResult {
    pub async fn confirm(&self, verification_code: &str) -> Result<UserCredential, FirebaseError> {
        let credential = PhoneAuthProvider::credential(&self.verification_id, verification_code);
        match &self.purpose {
            Purpose::SignIn => self.auth.sign_in(&AuthCredential::Phone(credential)).await,
            Purpose::Link(user) => self.auth.link_with_credential(user, &credential).await,
            Purpose::Reauthenticate(user) => {
                self.auth
                    .reauthenticate_with_credential(user, &credential)
                    .await
            }
        }
    }
}

struct SentCode {
    verification_id: String,
    retrieves: bool,
}

struct Retrieval {
    heard: Rc<RefCell<Heard>>,
    _subscriptions: [Subscription; 2],
}

#[derive(Default)]
struct Heard {
    wanted: Option<String>,
    early: Vec<PhoneAuthSnapshot>,
    waiting: Option<oneshot::Sender<PhoneAuthSnapshot>>,
}

impl Heard {
    fn hear(&mut self, snapshot: PhoneAuthSnapshot) {
        if self.wanted.as_deref() != Some(snapshot.verification_id.as_str()) {
            self.early.push(snapshot);
        } else if let Some(waiting) = self.waiting.take() {
            let _ = waiting.send(snapshot);
        }
    }
}

impl Retrieval {
    fn listen() -> Self {
        let heard = Rc::new(RefCell::new(Heard::default()));
        let (retrieved, timed_out) = (Rc::clone(&heard), Rc::clone(&heard));
        let host = default_host();
        let subscriptions = [
            host.on(
                "firebase.auth.codeAutoRetrieved",
                Rc::new(move |payload: &JsonValue| {
                    if let Ok(event) =
                        serde_json::from_value::<AuthCodeAutoRetrievedEvent>(payload.clone())
                    {
                        retrieved.borrow_mut().hear(PhoneAuthSnapshot::new(
                            PhoneAuthState::AutoVerified,
                            &event.verification_id,
                            Some(event.code),
                        ));
                    }
                }),
            ),
            host.on(
                "firebase.auth.codeAutoRetrievalTimeout",
                Rc::new(move |payload: &JsonValue| {
                    if let Ok(event) =
                        serde_json::from_value::<AuthCodeAutoRetrievalTimeoutEvent>(payload.clone())
                    {
                        timed_out.borrow_mut().hear(PhoneAuthSnapshot::new(
                            PhoneAuthState::AutoVerifyTimeout,
                            &event.verification_id,
                            None,
                        ));
                    }
                }),
            ),
        ];
        Self {
            heard,
            _subscriptions: subscriptions,
        }
    }

    async fn of(&self, verification_id: &str, timeout: Duration) -> PhoneAuthSnapshot {
        let (send, receive) = oneshot::channel();
        {
            let mut heard = self.heard.borrow_mut();
            let early = heard
                .early
                .iter()
                .position(|snapshot| snapshot.verification_id == verification_id);
            if let Some(index) = early {
                return heard.early.remove(index);
            }
            heard.wanted = Some(verification_id.to_owned());
            heard.waiting = Some(send);
        }
        match select(receive, std::pin::pin!(timer(timeout))).await {
            Either::Left((Ok(snapshot), _)) => snapshot,
            _ => PhoneAuthSnapshot::new(PhoneAuthState::AutoVerifyTimeout, verification_id, None),
        }
    }
}

fn session_info_of(reply: &JsonValue) -> Result<String, FirebaseError> {
    text_of(reply, "sessionInfo").ok_or_else(|| missing("sessionInfo"))
}

fn held_session_info(reply: &JsonValue, holder: &str) -> Result<String, FirebaseError> {
    session_info_of(reply.get(holder).unwrap_or(&JsonValue::Null))
}

impl Auth {
    pub async fn sign_in_with_phone_number(
        &self,
        phone_number: &str,
        verifier: Verifier<'_>,
        force_resend: bool,
    ) -> Result<ConfirmationResult, FirebaseError> {
        self.confirmation(phone_number, verifier, force_resend, Purpose::SignIn)
            .await
    }

    pub async fn link_with_phone_number(
        &self,
        user: &AuthUser,
        phone_number: &str,
        verifier: Verifier<'_>,
    ) -> Result<ConfirmationResult, FirebaseError> {
        let purpose = Purpose::Link(Box::new(user.clone()));
        self.confirmation(phone_number, verifier, false, purpose)
            .await
    }

    pub async fn reauthenticate_with_phone_number(
        &self,
        user: &AuthUser,
        phone_number: &str,
        verifier: Verifier<'_>,
    ) -> Result<ConfirmationResult, FirebaseError> {
        let purpose = Purpose::Reauthenticate(Box::new(user.clone()));
        self.confirmation(phone_number, verifier, false, purpose)
            .await
    }

    pub async fn update_phone_number(
        &self,
        user: &AuthUser,
        credential: &PhoneAuthCredential,
    ) -> Result<AuthUser, FirebaseError> {
        let credential = AuthCredential::Phone(credential.clone());
        Ok(self
            .link(user, &credential, ExchangeMode::Update)
            .await?
            .user)
    }

    pub async fn verify_phone_number(
        &self,
        phone_number: &str,
        options: VerifyPhoneOptions,
        verifier: Verifier<'_>,
        on_snapshot: impl Fn(&PhoneAuthSnapshot),
    ) -> Result<PhoneAuthSnapshot, FirebaseError> {
        let retrieval = Retrieval::listen();
        let sent = match self.send_code(phone_number, verifier, &options).await {
            Ok(sent) => sent,
            Err(error) => {
                on_snapshot(&PhoneAuthSnapshot {
                    error: Some(error.clone()),
                    ..PhoneAuthSnapshot::new(PhoneAuthState::Error, "", None)
                });
                return Err(error);
            }
        };
        let id = &sent.verification_id;
        let snapshot = PhoneAuthSnapshot::new(PhoneAuthState::CodeSent, id, None);
        on_snapshot(&snapshot);
        if !sent.retrieves {
            return Ok(snapshot);
        }
        let timeout = options.timeout.unwrap_or(AUTO_RETRIEVAL);
        let last = retrieval.of(id, timeout).await;
        on_snapshot(&last);
        Ok(last)
    }

    pub async fn verify_phone_number_for_multi_factor(
        &self,
        session: &MultiFactorSession,
        phone_number: &str,
        verifier: Verifier<'_>,
    ) -> Result<String, FirebaseError> {
        let user = session.enrolling()?;
        let mut info = self.proof_from(verifier).await?;
        info["phoneNumber"] = json!(phone_number);
        let body = json!({ "phoneEnrollmentInfo": info });
        let reply = self
            .post_as(user, "v2", "accounts/mfaEnrollment:start", body)
            .await?;
        held_session_info(&reply, "phoneSessionInfo")
    }

    pub async fn verify_phone_number_with_multi_factor_info(
        &self,
        factor_uid: &str,
        session: &MultiFactorSession,
        verifier: Verifier<'_>,
    ) -> Result<String, FirebaseError> {
        let body = json!({
            "mfaPendingCredential": session.signing_in()?,
            "mfaEnrollmentId": factor_uid,
            "phoneSignInInfo": self.proof_from(verifier).await?,
        });
        let reply = self.post("v2", "accounts/mfaSignIn:start", body).await?;
        held_session_info(&reply, "phoneResponseInfo")
    }

    async fn confirmation(
        &self,
        phone_number: &str,
        verifier: Verifier<'_>,
        force_resend: bool,
        purpose: Purpose,
    ) -> Result<ConfirmationResult, FirebaseError> {
        let options = VerifyPhoneOptions {
            force_resend,
            ..VerifyPhoneOptions::default()
        };
        let sent = self.send_code(phone_number, verifier, &options).await?;
        Ok(ConfirmationResult {
            verification_id: sent.verification_id,
            auth: self.clone(),
            purpose,
        })
    }

    fn skips_verification(&self) -> bool {
        self.emulator_config().is_some() || self.settings().app_verification_disabled_for_testing()
    }

    async fn proof_from(&self, verifier: Verifier<'_>) -> Result<JsonValue, FirebaseError> {
        match verifier {
            Some(verifier) => Ok(json!({ "recaptchaToken": verifier.verify().await? })),
            None if self.skips_verification() => Ok(json!({})),
            None => Err(FirebaseError::new(
                MISSING_APP_CREDENTIAL,
                "a second factor by SMS needs an ApplicationVerifier",
            )),
        }
    }

    async fn send_code(
        &self,
        phone_number: &str,
        verifier: Verifier<'_>,
        options: &VerifyPhoneOptions,
    ) -> Result<SentCode, FirebaseError> {
        if phone_number.trim().is_empty() {
            return Err(FirebaseError::new(
                MISSING_PHONE_NUMBER,
                "the phone number is empty",
            ));
        }
        if verifier.is_some() || self.skips_verification() {
            let mut body = self.proof_from(verifier).await?;
            body["phoneNumber"] = json!(phone_number);
            let reply = self
                .post("v1", "accounts:sendVerificationCode", body)
                .await?;
            return Ok(SentCode {
                verification_id: session_info_of(&reply)?,
                retrieves: false,
            });
        }
        let settings = self.settings();
        let timeout = options
            .timeout
            .map(|timeout| i64::try_from(timeout.as_millis()).unwrap_or(i64::MAX));
        let reply = native::verify_phone(&AuthVerifyPhoneArgs {
            app: Some(self.name().to_owned()),
            phone_number: phone_number.to_owned(),
            timeout_ms: timeout,
            resend_token: self
                .resend_token(phone_number)
                .filter(|_| options.force_resend),
            force_recaptcha: settings.force_recaptcha_flow_for_testing().then_some(true),
            test_sms_code: settings.auto_retrieved_sms_code(phone_number),
        })
        .await?;
        if let Some(token) = reply.resend_token {
            self.keep_resend_token(phone_number, token);
        }
        Ok(SentCode {
            verification_id: reply.verification_id,
            retrieves: try_os() == Some(Os::Android),
        })
    }
}
