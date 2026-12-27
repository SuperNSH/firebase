use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::future::join;
use nsh_core::{
    platform::{HttpBody, HttpRequest},
    prelude::{spawn, timer},
};
use nsh_firebase_auth::*;
use nsh_firebase_core::{FirebaseError, FirebaseOptions, delete_app, initialize_app, lock};
use nsh_testing::{StubNetwork, StubResponse, StubRoute};
use serde_json::{Value as JsonValue, json};

mod support;

const V1: &str = "http://127.0.0.1:19099/identitytoolkit.googleapis.com/v1";
const V2: &str = "http://127.0.0.1:19099/identitytoolkit.googleapis.com/v2";
const TOKEN: &str = "http://127.0.0.1:19099/securetoken.googleapis.com/v1/token";
const KEY: &str = "?key=demo-nsh-fake-api-key";
const GOOGLE: &str = "https://identitytoolkit.googleapis.com/v1";
const EMAIL: &str = "demo@demo-nsh.test";
const PASSWORD: &str = "fake-password-1";

type Log = Arc<Mutex<Vec<(String, String, String)>>>;

#[derive(Default)]
struct Server {
    routes: Vec<(String, StubRoute)>,
    log: Log,
}

impl Server {
    fn answers(mut self, route: String, status: u16, body: JsonValue) -> Self {
        let log = Arc::clone(&self.log);
        let handler = move |request: HttpRequest, reply: nsh_testing::StubReply| {
            let sent = match &request.body {
                HttpBody::Bytes(bytes) => String::from_utf8_lossy(bytes).into_owned(),
                _ => String::new(),
            };
            let headers = format!("{:?}", request.headers);
            lock(&log).push((request.url.clone(), sent, headers));
            let mut response = StubResponse::default();
            response.status = status;
            response.body = body.to_string().into_bytes();
            reply.send(response);
        };
        self.routes
            .push((route, StubRoute::Handler(Arc::new(handler))));
        self
    }

    fn signs_in(self) -> Self {
        self.answers(
            format!("POST {V1}/accounts:signInWithPassword{KEY}"),
            200,
            session("id-token-1"),
        )
        .knows_the_user()
    }

    fn knows_the_user(self) -> Self {
        self.answers(
            format!("POST {V1}/accounts:lookup{KEY}"),
            200,
            json!({ "users": [{ "localId": "uid-1", "email": EMAIL }] }),
        )
    }

    fn refreshes(self) -> Self {
        self.answers(
            format!("POST {TOKEN}{KEY}"),
            200,
            json!({ "id_token": "id-token-2", "refresh_token": "refresh-2", "expires_in": "3600" }),
        )
    }

    fn start(self, scenario: support::Scenario) -> (support::Running, Log) {
        let network = Arc::new(StubNetwork::new(self.routes));
        (support::start(scenario, network, true), self.log)
    }

    fn run(self, scenario: support::Scenario) -> JsonValue {
        self.start(scenario).0.outcome()
    }
}

fn session(id_token: &str) -> JsonValue {
    json!({
        "idToken": id_token,
        "refreshToken": "refresh-1",
        "expiresIn": "3600",
        "localId": "uid-1",
    })
}

fn refusal(message: &str) -> JsonValue {
    json!({ "error": { "code": 400, "message": message } })
}

fn sent(log: &Log, part: &str) -> Vec<JsonValue> {
    lock(log)
        .iter()
        .filter(|(url, _, _)| url.contains(part))
        .map(|(_, body, _)| serde_json::from_str(body).unwrap_or_else(|_| json!(body)))
        .collect()
}

fn auth_with(store: Arc<dyn KeyValueStore>) -> Auth {
    let app = initialize_app(FirebaseOptions::demo(), "auth-stubs").unwrap();
    Auth::new(app, store)
}

fn fresh_auth() -> Auth {
    auth_with(Arc::new(MemoryStore::new()))
}

fn production_auth() -> Auth {
    let options = FirebaseOptions {
        api_key: "fake-key".to_owned(),
        app_id: "1:000000000000:web:demo".to_owned(),
        project_id: "demo-nsh".to_owned(),
        auth_domain: Some("demo-nsh.firebaseapp.com".to_owned()),
        ..FirebaseOptions::default()
    };
    let app = initialize_app(options, "auth-production").unwrap();
    Auth::new(app, Arc::new(MemoryStore::new()))
}

async fn signed_in(auth: &Auth) -> Result<AuthUser, FirebaseError> {
    auth.sign_in_with_email_and_password(EMAIL, PASSWORD).await
}

fn current(auth: &Auth) -> Option<AuthUser> {
    auth.user().get_untracked()
}

fn code_of<T>(result: Result<T, FirebaseError>) -> String {
    result
        .err()
        .map_or_else(|| "resolved".to_owned(), |error| error.code)
}

fn jwt() -> &'static str {
    "header.eyJzdWIiOiJ1aWQtMSIsImV4cCI6NzIwMCwiaWF0IjozNjAwfQ.signature"
}

#[test]
fn production_options_reach_googles_two_hosts() {
    let server = Server::default()
        .answers(
            format!("POST {GOOGLE}/accounts:signInWithPassword?key=fake-key"),
            200,
            session("id-token-1"),
        )
        .answers(
            format!("POST {GOOGLE}/accounts:lookup?key=fake-key"),
            200,
            json!({ "users": [{ "localId": "uid-1" }] }),
        )
        .answers(
            "POST https://securetoken.googleapis.com/v1/token?key=fake-key".to_owned(),
            200,
            json!({ "id_token": "id-token-2", "refresh_token": "r", "expires_in": "3600" }),
        );
    let outcome = server.run(|| {
        Box::pin(async {
            let auth = production_auth();
            let user = signed_in(&auth).await?;
            let refreshed = auth.get_id_token(&user, true).await?;
            Ok(json!([
                user.uid,
                refreshed,
                auth.app().auth_token(false).await?
            ]))
        })
    });
    assert_eq!(outcome, json!(["uid-1", "id-token-2", "id-token-2"]));
}

#[test]
fn a_sign_out_during_a_refresh_stays_signed_out() {
    let outcome = Server::default().signs_in().refreshes().run(|| {
        Box::pin(async {
            let store = Arc::new(MemoryStore::new());
            let auth = auth_with(store.clone());
            signed_in(&auth).await?;
            let (_, ()) = join(auth.refresh_now(), async { auth.sign_out() }).await;
            Ok(json!([
                current(&auth).map(|user| user.uid),
                store.get("nsh.firebase.auth.auth-stubs"),
            ]))
        })
    });
    assert_eq!(outcome, json!([null, null]));
}

#[test]
fn concurrent_refreshes_share_one_request() {
    let (running, log) = Server::default().signs_in().refreshes().start(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let user = signed_in(&auth).await?;
            let (first, second) = join(auth.get_id_token(&user, true), auth.refresh_now()).await;
            Ok(json!([first?, second?.id_token]))
        })
    });
    assert_eq!(running.outcome(), json!(["id-token-2", "id-token-2"]));
    assert_eq!(sent(&log, "securetoken").len(), 1);
}

#[test]
fn the_token_refreshes_by_itself_before_it_expires() {
    let (mut running, log) = Server::default().signs_in().refreshes().start(|| {
        Box::pin(async {
            let auth = fresh_auth();
            signed_in(&auth).await?;
            loop {
                let token = current(&auth).map(|user| user.id_token);
                if token.as_deref() != Some("id-token-1") {
                    return Ok(json!(token));
                }
                timer(Duration::from_secs(1)).await;
            }
        })
    });
    running.app.settle();
    running
        .app
        .fast_forward(Duration::from_secs(3_290))
        .unwrap();
    assert!(sent(&log, "securetoken").is_empty());
    for _ in 0..4 {
        running.app.fast_forward(Duration::from_secs(10)).unwrap();
    }
    assert_eq!(running.outcome(), json!("id-token-2"));
    assert_eq!(sent(&log, "securetoken").len(), 1);
}

#[test]
fn an_account_disabled_on_the_server_signs_out_on_refresh() {
    let outcome = Server::default()
        .signs_in()
        .answers(format!("POST {TOKEN}{KEY}"), 400, refusal("USER_DISABLED"))
        .run(|| {
            Box::pin(async {
                let auth = fresh_auth();
                signed_in(&auth).await?;
                Ok(json!([
                    code_of(auth.refresh_now().await),
                    current(&auth).map(|user| user.uid)
                ]))
            })
        });
    assert_eq!(outcome, json!(["auth/user-disabled", null]));
}

#[test]
fn a_callback_before_the_state_change_can_refuse_it() {
    let outcome = Server::default().signs_in().run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let undone = Rc::new(Cell::new(0));
            let undo = Rc::clone(&undone);
            let _first = auth.before_auth_state_changed(
                |_| Ok(()),
                Some(Rc::new(move || undo.set(undo.get() + 1))),
            );
            let refuse = auth.before_auth_state_changed(
                |_| Err(FirebaseError::new("app/no", "not today")),
                None,
            );
            let code = code_of(signed_in(&auth).await);
            let refused = current(&auth).is_none();
            drop(refuse);
            let user = signed_in(&auth).await?;
            Ok(json!([code, refused, undone.get(), user.uid]))
        })
    });
    assert_eq!(outcome, json!(["auth/login-blocked", true, 1, "uid-1"]));
}

#[test]
fn an_account_with_another_sign_in_method_hands_back_the_credential() {
    let outcome = Server::default()
        .answers(
            format!("POST {V1}/accounts:signInWithIdp{KEY}"),
            200,
            json!({
                "needConfirmation": true,
                "email": EMAIL,
                "providerId": "google.com",
                "oauthIdToken": "google-token",
            }),
        )
        .run(|| {
            Box::pin(async {
                let auth = fresh_auth();
                let credential = GoogleAuthProvider::credential(Some("google-token"), None);
                let error = auth
                    .sign_in_with_credential(&credential)
                    .await
                    .err()
                    .unwrap();
                let carried = auth.credential_from_error(&error);
                let Some(AuthCredential::OAuth(carried)) = carried else {
                    return Ok(json!("no credential"));
                };
                Ok(json!([error.code, carried.id_token]))
            })
        });
    assert_eq!(
        outcome,
        json!([
            "auth/account-exists-with-different-credential",
            "google-token"
        ])
    );
}

#[test]
fn a_totp_factor_enrolls_with_its_secret() {
    let (running, log) = Server::default()
        .signs_in()
        .answers(
            format!("POST {V2}/accounts/mfaEnrollment:start{KEY}"),
            200,
            json!({ "totpSessionInfo": {
                "sharedSecretKey": "SECRET",
                "verificationCodeLength": 6,
                "hashingAlgorithm": "SHA1",
                "periodSec": 30,
                "sessionInfo": "totp-session",
                "finalizeEnrollmentTime": "2026-01-01T10:00:00Z",
            } }),
        )
        .answers(
            format!("POST {V2}/accounts/mfaEnrollment:finalize{KEY}"),
            200,
            json!({ "idToken": jwt(), "refreshToken": "refresh-2" }),
        )
        .start(|| {
            Box::pin(async {
                let auth = fresh_auth();
                let user = signed_in(&auth).await?;
                let factors = auth.multi_factor(&user);
                let session = factors.get_session();
                let secret = TotpMultiFactorGenerator::generate_secret(&session).await?;
                let assertion =
                    TotpMultiFactorGenerator::assertion_for_enrollment(&secret, "123456");
                let user = factors.enroll(&assertion, Some("app")).await?;
                Ok(json!([
                    secret.secret_key,
                    secret.code_length,
                    secret.enrollment_completion_deadline,
                    user.id_token == jwt(),
                ]))
            })
        });
    assert_eq!(
        running.outcome(),
        json!(["SECRET", 6, "2026-01-01T10:00:00Z", true])
    );
    assert_eq!(
        sent(&log, "mfaEnrollment:finalize"),
        [json!({
            "totpVerificationInfo": {
                "sessionInfo": "totp-session",
                "verificationCode": "123456",
            },
            "displayName": "app",
            "idToken": "id-token-1",
        })]
    );
}

#[test]
fn a_totp_factor_finishes_a_sign_in_and_no_error_shows_the_pending_credential() {
    let (running, log) = Server::default()
        .answers(
            format!("POST {V1}/accounts:signInWithPassword{KEY}"),
            200,
            json!({
                "localId": "uid-1",
                "email": EMAIL,
                "mfaPendingCredential": "pending-secret",
                "mfaInfo": [{
                    "mfaEnrollmentId": "factor-1",
                    "enrolledAt": "2026-01-01T10:00:00Z",
                    "totpInfo": {},
                }],
            }),
        )
        .knows_the_user()
        .answers(
            format!("POST {V2}/accounts/mfaSignIn:finalize{KEY}"),
            200,
            json!({ "idToken": jwt(), "refreshToken": "refresh-2" }),
        )
        .start(|| {
            Box::pin(async {
                let auth = fresh_auth();
                let error = signed_in(&auth).await.err().unwrap();
                let resolver = auth.multi_factor_resolver(&error).unwrap();
                let hint = &resolver.hints[0];
                let assertion =
                    TotpMultiFactorGenerator::assertion_for_sign_in(&hint.uid, "123456");
                let user = resolver.resolve_sign_in(&assertion).await?.user;
                let shown = format!("{error:?} {error} {resolver:?} {auth:?}");
                Ok(json!([
                    error.code,
                    hint.factor_id.as_str(),
                    user.uid,
                    shown.contains("pending-secret"),
                ]))
            })
        });
    assert_eq!(
        running.outcome(),
        json!(["auth/multi-factor-auth-required", "totp", "uid-1", false])
    );
    assert_eq!(
        sent(&log, "mfaSignIn:finalize"),
        [json!({
            "mfaPendingCredential": "pending-secret",
            "mfaEnrollmentId": "factor-1",
            "totpVerificationInfo": { "verificationCode": "123456" },
        })]
    );
}

#[test]
fn a_password_is_checked_against_the_projects_policy() {
    let outcome = Server::default()
        .answers(
            format!("GET {V2}/passwordPolicy{KEY}"),
            200,
            json!({ "customStrengthOptions": { "minPasswordLength": 8 } }),
        )
        .run(|| {
            Box::pin(async {
                let auth = fresh_auth();
                Ok(json!([
                    auth.validate_password("1234567").await?.is_valid,
                    auth.validate_password("12345678").await?.is_valid,
                ]))
            })
        });
    assert_eq!(outcome, json!([false, true]));
}

#[test]
fn revoking_an_apple_token_names_the_user() {
    let (running, log) = Server::default()
        .signs_in()
        .answers(
            format!("POST {V2}/accounts:revokeToken{KEY}"),
            200,
            json!({}),
        )
        .start(|| {
            Box::pin(async {
                let auth = fresh_auth();
                let signed_out = code_of(auth.revoke_token("code").await);
                signed_in(&auth).await?;
                auth.revoke_token("apple-code").await?;
                Ok(json!(signed_out))
            })
        });
    assert_eq!(running.outcome(), json!("auth/no-current-user"));
    assert_eq!(
        sent(&log, "revokeToken"),
        [json!({
            "providerId": "apple.com",
            "tokenType": "CODE",
            "token": "apple-code",
            "idToken": "id-token-1",
        })]
    );
}

#[test]
fn enforced_recaptcha_enterprise_is_reported_and_audited_is_not() {
    for (state, code) in [
        ("ENFORCE", "auth/missing-recaptcha-token"),
        ("AUDIT", "resolved"),
    ] {
        let route = format!(
            "GET {V2}/recaptchaConfig{KEY}&clientType=CLIENT_TYPE_WEB&version=RECAPTCHA_ENTERPRISE"
        );
        let enforcement = json!({ "recaptchaEnforcementState": [
            { "provider": "EMAIL_PASSWORD_PROVIDER", "enforcementState": state },
        ] });
        let outcome = Server::default().answers(route, 200, enforcement).run(|| {
            Box::pin(async {
                let auth = fresh_auth();
                Ok(json!(code_of(auth.initialize_recaptcha_config().await)))
            })
        });
        assert_eq!(outcome, json!(code));
    }
}

struct Proof;

impl ApplicationVerifier for Proof {
    fn kind(&self) -> &str {
        "recaptcha"
    }

    fn verify(&self) -> futures_util::future::LocalBoxFuture<'_, Result<String, FirebaseError>> {
        Box::pin(async { Ok("proof".to_owned()) })
    }
}

#[test]
fn a_phone_sign_in_sends_the_verifiers_proof_and_needs_one_outside_tests() {
    let (running, log) = Server::default()
        .answers(
            format!("POST {GOOGLE}/accounts:sendVerificationCode?key=fake-key"),
            200,
            json!({ "sessionInfo": "sms-session" }),
        )
        .start(|| {
            Box::pin(async {
                let auth = production_auth();
                let number = "+15555550100";
                let sent = auth
                    .sign_in_with_phone_number(number, Some(&Proof), false)
                    .await?;
                let unproven = auth.sign_in_with_phone_number(number, None, false).await;
                auth.settings()
                    .set_app_verification_disabled_for_testing(true);
                let testing = auth.sign_in_with_phone_number(number, None, false).await;
                Ok(json!([
                    sent.verification_id,
                    code_of(unproven),
                    code_of(testing)
                ]))
            })
        });
    assert_eq!(
        running.outcome(),
        json!(["sms-session", "core/unavailable", "resolved"])
    );
    assert_eq!(
        sent(&log, "sendVerificationCode"),
        [
            json!({ "phoneNumber": "+15555550100", "recaptchaToken": "proof" }),
            json!({ "phoneNumber": "+15555550100" }),
        ]
    );
}

#[test]
fn what_this_build_cannot_do_rejects_as_unavailable() {
    let outcome = Server::default().run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let provider = GoogleAuthProvider::provider();
            let redirect = auth.get_redirect_result().await?;
            Ok(json!([
                code_of(auth.sign_in_with_provider(&provider).await),
                code_of(auth.use_user_access_group(Some("group")).await),
                redirect.is_none(),
            ]))
        })
    });
    assert_eq!(
        outcome,
        json!(["core/unavailable", "core/unavailable", true])
    );
}

#[test]
fn an_email_action_carries_the_language() {
    let (running, log) = Server::default()
        .answers(
            format!("POST {V1}/accounts:sendOobCode{KEY}"),
            200,
            json!({}),
        )
        .start(|| {
            Box::pin(async {
                let auth = fresh_auth();
                auth.set_language_code(Some("fr"));
                auth.send_password_reset_email(EMAIL, None).await?;
                Ok(json!(auth.get_custom_auth_domain()))
            })
        });
    assert_eq!(running.outcome(), json!("demo-nsh.firebaseapp.com"));
    assert_eq!(
        sent(&log, "sendOobCode"),
        [json!({ "requestType": "PASSWORD_RESET", "email": EMAIL })]
    );
    let (_, _, headers) = lock(&log)[0].clone();
    assert!(headers.contains("X-Firebase-Locale"), "{headers}");
}

#[test]
fn one_app_has_one_auth_whose_store_can_change() {
    let outcome = Server::default().signs_in().run(|| {
        Box::pin(async {
            let app = initialize_app(FirebaseOptions::demo(), "auth-instances").unwrap();
            let auth = initialize_auth(&app, Arc::new(MemoryStore::new()));
            auth.use_emulator("http://127.0.0.1:19099", true)?;
            let bad = code_of(auth.use_emulator("ftp://nowhere", false));
            signed_in(&auth).await?;
            let same = get_auth(&app).user().get_untracked().map(|user| user.uid);
            let store = Arc::new(MemoryStore::new());
            auth.set_persistence(store.clone());
            let stored = store
                .get("nsh.firebase.auth.auth-instances")
                .is_some_and(|record| record.contains("uid-1"));
            let config = auth.emulator_config().unwrap();
            delete_app(&app);
            let deleted = code_of(signed_in(&auth).await);
            Ok(json!([
                same,
                bad,
                stored,
                config.host,
                config.port,
                config.disable_warnings,
                deleted
            ]))
        })
    });
    assert_eq!(
        outcome,
        json!([
            "uid-1",
            "auth/invalid-emulator-scheme",
            true,
            "127.0.0.1",
            19099,
            true,
            "core/app-deleted"
        ])
    );
}

#[test]
fn the_apps_token_hub_follows_the_session() {
    let outcome = Server::default().signs_in().run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let app = Arc::clone(auth.app());
            let heard = Rc::new(RefCell::new(Vec::new()));
            let hears = Rc::clone(&heard);
            let _listening = app.on_auth_token_changed(move |token| {
                hears.borrow_mut().push(token.map(str::to_owned));
            });
            let before = app.auth_token(false).await?;
            signed_in(&auth).await?;
            let during = app.auth_token(false).await?;
            auth.sign_out();
            let after = app.auth_token(false).await?;
            let heard = heard.borrow().clone();
            Ok(json!([before, during, after, heard]))
        })
    });
    assert_eq!(
        outcome,
        json!([null, "id-token-1", null, ["id-token-1", null]])
    );
}

#[test]
fn a_recaptcha_resolves_refuses_cancels_and_times_out() {
    let server = Server::default().answers(
        format!("GET {GOOGLE}/recaptchaParams?key=fake-key"),
        200,
        json!({ "recaptchaSiteKey": "site-key" }),
    );
    let (mut running, _) = server.start(|| {
        Box::pin(async {
            let auth = production_auth();
            let options = RecaptchaOptions {
                verifier_url: None,
                timeout: Some(Duration::from_secs(5)),
            };
            let verifier = RecaptchaVerifier::new(&auth, options);
            let hidden = code_of(verifier.solve().await);
            let _view = recaptcha_view(&verifier);
            let page = |act: fn(&RecaptchaVerifier)| {
                let verifier = verifier.clone();
                spawn(async move {
                    while verifier.challenge().get_untracked().is_none() {
                        timer(Duration::from_millis(1)).await;
                    }
                    act(&verifier);
                });
            };
            page(|verifier| {
                verifier.receive("nonsense");
                verifier.receive(r#"{"type":"token","token":"proof"}"#);
            });
            let token = verifier.solve().await?;
            let closed = verifier.challenge().get_untracked().is_none();
            page(|verifier| verifier.receive(r#"{"type":"expired"}"#));
            let expired = code_of(verifier.solve().await);
            page(RecaptchaVerifier::cancel);
            let cancelled = code_of(verifier.solve().await);
            page(|verifier| verifier.page_failed(true));
            let no_page = code_of(verifier.solve().await);
            let timed_out = code_of(verifier.solve().await);
            Ok(json!([
                hidden, token, closed, expired, cancelled, no_page, timed_out
            ]))
        })
    });
    for _ in 0..8 {
        running.app.run_for(Duration::from_secs(1)).unwrap();
    }
    assert_eq!(
        running.outcome(),
        json!([
            "auth/invalid-argument",
            "proof",
            true,
            "auth/captcha-check-failed",
            "core/cancelled",
            "core/unavailable",
            "core/timeout",
        ])
    );
}
