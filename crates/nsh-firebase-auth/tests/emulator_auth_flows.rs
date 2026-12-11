use std::{cell::RefCell, rc::Rc, sync::Arc};

use nsh_core::platform::HttpRequest;
use nsh_firebase_auth::*;
use nsh_firebase_core::{FirebaseError, FirebaseOptions, initialize_app, send};
use nsh_testing::UreqNetwork;
use serde_json::{Value as JsonValue, json};

mod support;

const PASSWORD: &str = "fake-password-1";
const NEW_PASSWORD: &str = "fake-password-2";
const EMULATOR: &str = "http://127.0.0.1:19099/emulator/v1/projects/demo-nsh";

fn run(scenario: support::Scenario) -> JsonValue {
    support::start(scenario, Arc::new(UreqNetwork::new()), false).outcome()
}

fn fresh_auth() -> Auth {
    let app = initialize_app(FirebaseOptions::demo(), "auth-flows").unwrap();
    Auth::new(app, Arc::new(MemoryStore::new()))
}

fn unique() -> String {
    let mut bytes = [0; 8];
    nsh_firebase_core::random_bytes(&mut bytes);
    format!("{:020}", u64::from_le_bytes(bytes))
}

fn new_email() -> String {
    format!("rust-{}@demo-nsh.test", unique())
}

fn new_phone() -> String {
    format!("+1555{}", &unique()[13..])
}

fn code_of<T>(result: Result<T, FirebaseError>) -> String {
    result
        .err()
        .map_or_else(|| "resolved".to_owned(), |error| error.code)
}

async fn last_of(list: &str, field: &str, value: &str) -> JsonValue {
    let reply = send(HttpRequest::get(format!("{EMULATOR}/{list}")))
        .await
        .unwrap();
    let reply: JsonValue = serde_json::from_str(&reply.text()).unwrap();
    let entries = reply[list].as_array().unwrap();
    entries
        .iter()
        .rfind(|entry| entry[field] == value)
        .unwrap()
        .clone()
}

async fn oob(email: &str, field: &str) -> String {
    let entry = last_of("oobCodes", "email", email).await;
    entry[field].as_str().unwrap().to_owned()
}

async fn sms(phone_number: &str) -> String {
    let entry = last_of("verificationCodes", "phoneNumber", phone_number).await;
    entry["code"].as_str().unwrap().to_owned()
}

fn google(sub: &str, email: &str) -> OAuthCredential {
    let token = json!({ "sub": sub, "email": email, "email_verified": true, "name": "Flow User" });
    GoogleAuthProvider::credential(Some(&token.to_string()), None)
}

fn providers(user: &AuthUser) -> Vec<String> {
    let mut providers: Vec<String> = user
        .provider_data
        .iter()
        .map(|info| info.provider_id.clone())
        .collect();
    providers.sort();
    providers
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_profile_is_read_changed_and_cleared() {
    let outcome = run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let email = new_email();
            let created =
                modular::create_user_with_email_and_password(&auth, &email, PASSWORD).await?;
            let update = ProfileUpdate {
                display_name: Some(Some("Ada".to_owned())),
                photo_url: Some(Some("https://demo-nsh.test/a.png".to_owned())),
            };
            let named = auth.update_profile(&created.user, &update).await?;
            let current = auth.user().get_untracked().unwrap();
            let cleared = auth.update_display_name(&named, None).await?;
            let result = auth.get_id_token_result(&cleared, true).await?;
            Ok(json!({
                "isNewUser": created.additional_user_info.is_new_user,
                "operationType": created.operation_type.as_str(),
                "named": [named.display_name, named.photo_url, current.display_name],
                "cleared": cleared.display_name,
                "providers": providers(&cleared),
                "created": cleared.metadata.creation_time.is_some(),
                "provider": result.sign_in_provider,
                "sub": result.claims["sub"] == created.user.uid.as_str(),
                "methods": auth.fetch_sign_in_methods_for_email(&email).await?,
            }))
        })
    });
    assert_eq!(
        outcome,
        json!({
            "isNewUser": true,
            "operationType": "signIn",
            "named": ["Ada", "https://demo-nsh.test/a.png", "Ada"],
            "cleared": null,
            "providers": ["password"],
            "created": true,
            "provider": "password",
            "sub": true,
            "methods": ["password"],
        })
    );
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn email_actions_verify_reset_and_move_an_account() {
    let outcome = run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let email = new_email();
            let user = auth
                .create_user_with_email_and_password(&email, PASSWORD)
                .await?;
            auth.send_email_verification(&user, None).await?;
            let verify = oob(&email, "oobCode").await;
            let info = auth.check_action_code(&verify).await?;
            auth.apply_action_code(&verify).await?;
            let user = auth.reload(&user).await?;
            let reused = code_of(auth.apply_action_code(&verify).await);
            auth.send_password_reset_email(&email, None).await?;
            let reset = oob(&email, "oobCode").await;
            let reset_email = auth.verify_password_reset_code(&reset).await?;
            auth.confirm_password_reset(&reset, NEW_PASSWORD).await?;
            let old = code_of(auth.sign_in_with_email_and_password(&email, PASSWORD).await);
            let again = auth
                .sign_in_with_email_and_password(&email, NEW_PASSWORD)
                .await?;
            let moved = new_email();
            auth.verify_before_update_email(&again, &moved, None)
                .await?;
            let change = oob(&email, "oobCode").await;
            let changed = auth.check_action_code(&change).await?;
            auth.apply_action_code(&change).await?;
            let last = auth
                .sign_in_with_email_and_password(&moved, NEW_PASSWORD)
                .await?;
            Ok(json!({
                "operation": info.operation.as_str(),
                "sameEmail": info.email.as_deref() == Some(email.as_str()),
                "emailVerified": user.email_verified,
                "reused": reused,
                "resetEmail": reset_email == email,
                "old": old,
                "change": [
                    changed.operation.as_str() == "VERIFY_AND_CHANGE_EMAIL",
                    changed.email.as_deref() == Some(moved.as_str()),
                    changed.previous_email.as_deref() == Some(email.as_str()),
                ],
                "moved": last.uid == user.uid && last.email.as_deref() == Some(moved.as_str()),
            }))
        })
    });
    assert_eq!(
        outcome,
        json!({
            "operation": "VERIFY_EMAIL",
            "sameEmail": true,
            "emailVerified": true,
            "reused": "auth/invalid-action-code",
            "resetEmail": true,
            "old": "auth/wrong-password",
            "change": [true, true, true],
            "moved": true,
        })
    );
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn an_email_link_signs_in() {
    let outcome = run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let email = new_email();
            let settings = ActionCodeSettings {
                url: "http://localhost/finish".to_owned(),
                handle_code_in_app: true,
                ..ActionCodeSettings::default()
            };
            auth.send_sign_in_link_to_email(&email, &settings).await?;
            let link = oob(&email, "oobLink").await;
            let is_link = auth.is_sign_in_with_email_link(&link);
            let result = auth.sign_in_with_email_link(&email, &link).await?;
            Ok(json!([
                is_link,
                result.additional_user_info.is_new_user,
                result.user.email.as_deref() == Some(email.as_str()),
                result.user.email_verified,
                code_of(
                    auth.send_sign_in_link_to_email(&email, &ActionCodeSettings::default())
                        .await
                ),
            ]))
        })
    });
    assert_eq!(
        outcome,
        json!([true, true, true, true, "auth/invalid-argument"])
    );
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn an_identity_provider_signs_in_and_a_taken_identity_does_not_link() {
    let outcome = run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let credential = google(&unique(), &new_email());
            let first = modular::sign_in_with_credential(&auth, &credential).await?;
            let again = modular::sign_in_with_credential(&auth, &credential).await?;
            let other = auth.sign_in_anonymously().await?;
            let error = auth
                .link_with_credential(&other, &credential)
                .await
                .err()
                .unwrap();
            let carried = auth.credential_from_error(&error);
            Ok(json!({
                "providerId": first.provider_id,
                "isNewUser": [
                    first.additional_user_info.is_new_user,
                    again.additional_user_info.is_new_user,
                ],
                "name": first.additional_user_info.profile.unwrap()["name"],
                "displayName": first.user.display_name,
                "sameUser": first.user.uid == again.user.uid,
                "taken": error.code,
                "carried": matches!(carried, Some(AuthCredential::OAuth(_))),
            }))
        })
    });
    assert_eq!(
        outcome,
        json!({
            "providerId": "google.com",
            "isNewUser": [true, false],
            "name": "Flow User",
            "displayName": "Flow User",
            "sameUser": true,
            "taken": "auth/credential-already-in-use",
            "carried": true,
        })
    );
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn an_anonymous_account_links_unlinks_reauthenticates_and_goes() {
    let outcome = run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let user = auth.sign_in_anonymously().await?;
            let same = auth.sign_in_anonymously().await?.uid == user.uid;
            let email = new_email();
            let credential = EmailAuthProvider::credential(&email, PASSWORD);
            let linked = auth.link_with_credential(&user, &credential).await?;
            let twice = code_of(auth.link_with_credential(&linked.user, &credential).await);
            let federated = auth
                .link_with_credential(&linked.user, &google(&unique(), &email))
                .await?
                .user;
            let both = providers(&federated);
            let left = auth.unlink(&federated, "google.com").await?;
            let absent = code_of(auth.unlink(&left, "github.com").await);
            let user = auth.update_password(&left, NEW_PASSWORD).await?;
            let credential = EmailAuthProvider::credential(&email, NEW_PASSWORD);
            auth.reauthenticate_with_credential(&user, &credential)
                .await?;
            let stranger = new_email();
            let others = fresh_auth();
            others
                .create_user_with_email_and_password(&stranger, PASSWORD)
                .await?;
            let credential = EmailAuthProvider::credential(&stranger, PASSWORD);
            let mismatch = code_of(
                auth.reauthenticate_with_credential(&user, &credential)
                    .await,
            );
            auth.delete_user(&user).await?;
            let gone = auth
                .sign_in_with_email_and_password(&email, NEW_PASSWORD)
                .await;
            Ok(json!({
                "same": same,
                "operationType": linked.operation_type.as_str(),
                "sameUser": linked.user.uid == user.uid,
                "isAnonymous": linked.user.is_anonymous,
                "twice": twice,
                "both": both,
                "left": providers(&left),
                "absent": absent,
                "mismatch": mismatch,
                "signedOut": auth.user().get_untracked().is_none(),
                "gone": code_of(gone),
            }))
        })
    });
    assert_eq!(
        outcome,
        json!({
            "same": true,
            "operationType": "link",
            "sameUser": true,
            "isAnonymous": false,
            "twice": "auth/provider-already-linked",
            "both": ["google.com", "password"],
            "left": ["password"],
            "absent": "auth/no-such-provider",
            "mismatch": "auth/user-mismatch",
            "signedOut": true,
            "gone": "auth/user-not-found",
        })
    );
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_phone_signs_in_moves_and_cannot_be_taken() {
    let outcome = run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let phone = new_phone();
            let confirmation = auth.sign_in_with_phone_number(&phone, None, false).await?;
            let wrong = code_of(confirmation.confirm("000000").await);
            let result = confirmation.confirm(&sms(&phone).await).await?;
            let moved = new_phone();
            let sent = auth
                .verify_phone_number(&moved, VerifyPhoneOptions::default(), None, |_| {})
                .await?;
            let credential =
                PhoneAuthProvider::credential(&sent.verification_id, &sms(&moved).await);
            let user = auth.update_phone_number(&result.user, &credential).await?;
            let others = fresh_auth();
            let other = others.sign_in_anonymously().await?;
            let confirmation = others.link_with_phone_number(&other, &moved, None).await?;
            let taken = confirmation
                .confirm(&sms(&moved).await)
                .await
                .err()
                .unwrap();
            Ok(json!({
                "wrong": wrong,
                "providerId": result.provider_id,
                "isNewUser": result.additional_user_info.is_new_user,
                "moved": user.phone_number.as_deref() == Some(moved.as_str()),
                "state": sent.state.as_str(),
                "taken": taken.code,
                "carried": matches!(
                    others.credential_from_error(&taken),
                    Some(AuthCredential::Phone(_))
                ),
                "invalid": code_of(auth.sign_in_with_phone_number("nonsense", None, false).await),
                "empty": code_of(auth.sign_in_with_phone_number(" ", None, false).await),
            }))
        })
    });
    assert_eq!(
        outcome,
        json!({
            "wrong": "auth/invalid-verification-code",
            "providerId": "phone",
            "isNewUser": true,
            "moved": true,
            "state": "sent",
            "taken": "auth/credential-already-in-use",
            "carried": true,
            "invalid": "auth/invalid-phone-number",
            "empty": "auth/missing-phone-number",
        })
    );
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_second_factor_enrolls_signs_in_and_leaves() {
    let outcome = run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let email = new_email();
            let user = auth
                .create_user_with_email_and_password(&email, PASSWORD)
                .await?;
            auth.send_email_verification(&user, None).await?;
            auth.apply_action_code(&oob(&email, "oobCode").await)
                .await?;
            let user = auth.reload(&user).await?;
            let phone = new_phone();
            let factors = auth.multi_factor(&user);
            let id = auth
                .verify_phone_number_for_multi_factor(&factors.get_session(), &phone, None)
                .await?;
            let credential = PhoneAuthProvider::credential(&id, &sms(&phone).await);
            let user = factors
                .enroll(
                    &PhoneMultiFactorGenerator::assertion(&credential),
                    Some("work phone"),
                )
                .await?;
            let enrolled = user.enrolled_factors[0].display_name.clone();
            auth.sign_out();
            let needed = auth
                .sign_in_with_email_and_password(&email, PASSWORD)
                .await
                .err()
                .unwrap();
            let resolver = auth.multi_factor_resolver(&needed).unwrap();
            let id = auth
                .verify_phone_number_with_multi_factor_info(
                    &resolver.hints[0].uid,
                    &resolver.session,
                    None,
                )
                .await?;
            let assertion = |code: &str| {
                PhoneMultiFactorGenerator::assertion(&PhoneAuthProvider::credential(&id, code))
            };
            let wrong = code_of(resolver.resolve_sign_in(&assertion("000000")).await);
            let resolved = resolver
                .resolve_sign_in(&assertion(&sms(&phone).await))
                .await?;
            let result = auth.get_id_token_result(&resolved.user, false).await?;
            let factor = &resolved.user.enrolled_factors[0];
            let left = auth
                .multi_factor(&resolved.user)
                .unenroll(&factor.uid)
                .await?;
            let plain = auth
                .sign_in_with_email_and_password(&email, PASSWORD)
                .await?;
            Ok(json!({
                "enrolled": enrolled,
                "needed": needed.code,
                "hint": resolver.hints[0].display_name,
                "wrong": wrong,
                "second": result.sign_in_second_factor,
                "left": left.enrolled_factors.len(),
                "plain": plain.uid == user.uid,
            }))
        })
    });
    assert_eq!(
        outcome,
        json!({
            "enrolled": "work phone",
            "needed": "auth/multi-factor-auth-required",
            "hint": "work phone",
            "wrong": "auth/invalid-verification-code",
            "second": "phone",
            "left": 0,
            "plain": true,
        })
    );
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_tenant_keeps_its_users() {
    let outcome = run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            auth.set_tenant_id(Some("tenant-rust"));
            let user = auth
                .create_user_with_email_and_password(&new_email(), PASSWORD)
                .await?;
            auth.get_id_token(&user, true).await?;
            let user = auth.update_display_name(&user, Some("Tenant")).await?;
            auth.set_tenant_id(Some("tenant-other"));
            Ok(json!([
                user.tenant_id,
                user.display_name,
                code_of(auth.update_current_user(Some(&user))),
            ]))
        })
    });
    assert_eq!(
        outcome,
        json!(["tenant-rust", "Tenant", "auth/tenant-id-mismatch"])
    );
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn a_custom_token_carries_its_claims() {
    let outcome = run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let uid = format!("custom-{}", unique());
            let token = json!({ "uid": uid, "claims": { "role": "x" } }).to_string();
            let user = auth.sign_in_with_custom_token(&token).await?;
            let result = auth.get_id_token_result(&user, false).await?;
            Ok(json!([
                user.uid == uid,
                user.is_anonymous,
                result.claims["role"]
            ]))
        })
    });
    assert_eq!(outcome, json!([true, false, "x"]));
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn the_observers_hear_what_changed_and_only_that() {
    let outcome = run(|| {
        Box::pin(async {
            let auth = fresh_auth();
            let heard = Rc::new(RefCell::new(Vec::new()));
            let (state, token, changed) = (Rc::clone(&heard), Rc::clone(&heard), Rc::clone(&heard));
            let say = |name: &str, user: Option<&AuthUser>| {
                format!("{name}:{}", if user.is_some() { "in" } else { "out" })
            };
            let _state =
                auth.on_auth_state_changed(move |user| state.borrow_mut().push(say("state", user)));
            let _token =
                auth.on_id_token_changed(move |user| token.borrow_mut().push(say("token", user)));
            let _user = auth.on_user_changed(move |user| {
                let name = user.and_then(|user| user.display_name.clone());
                changed
                    .borrow_mut()
                    .push(format!("user:{}", name.unwrap_or_default()));
            });
            let user = auth.sign_in_anonymously().await?;
            auth.update_display_name(&user, Some("Ada")).await?;
            auth.sign_out();
            let mut said = heard.borrow().clone();
            said.dedup();
            Ok(json!(said))
        })
    });
    assert_eq!(
        outcome,
        json!([
            "state:out",
            "token:out",
            "user:",
            "state:in",
            "token:in",
            "user:",
            "user:Ada",
            "state:out",
            "token:out",
            "user:",
        ])
    );
}
