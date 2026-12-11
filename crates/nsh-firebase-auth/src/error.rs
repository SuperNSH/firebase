use nsh_firebase_core::FirebaseError;

pub const EMAIL_ALREADY_IN_USE: &str = "auth/email-already-in-use";
pub const USER_NOT_FOUND: &str = "auth/user-not-found";
pub const WRONG_PASSWORD: &str = "auth/wrong-password";
pub const INVALID_CREDENTIAL: &str = "auth/invalid-credential";
pub const INVALID_EMAIL: &str = "auth/invalid-email";
pub const WEAK_PASSWORD: &str = "auth/weak-password";
pub const USER_DISABLED: &str = "auth/user-disabled";
pub const OPERATION_NOT_ALLOWED: &str = "auth/operation-not-allowed";
pub const TOO_MANY_REQUESTS: &str = "auth/too-many-requests";
pub const INVALID_CUSTOM_TOKEN: &str = "auth/invalid-custom-token";
pub const CUSTOM_TOKEN_MISMATCH: &str = "auth/custom-token-mismatch";
pub const INVALID_REFRESH_TOKEN: &str = "auth/invalid-refresh-token";
pub const USER_TOKEN_EXPIRED: &str = "auth/user-token-expired";
pub const PROJECT_NOT_FOUND: &str = "auth/project-not-found";
pub const INVALID_API_KEY: &str = "auth/invalid-api-key";
pub const INVALID_ARGUMENT: &str = "auth/invalid-argument";
pub const NO_CURRENT_USER: &str = "auth/no-current-user";
pub const REFRESH_IN_PROGRESS: &str = "auth/refresh-in-progress";
pub const INVALID_RESPONSE: &str = "auth/invalid-response";
pub const INTERNAL_ERROR: &str = "auth/internal-error";
pub const REQUEST_FAILED: &str = "auth/request-failed";
pub const ACCOUNT_EXISTS_WITH_DIFFERENT_CREDENTIAL: &str =
    "auth/account-exists-with-different-credential";
pub const ADMIN_RESTRICTED_OPERATION: &str = "auth/admin-restricted-operation";
pub const AUTH_DOMAIN_CONFIG_REQUIRED: &str = "auth/auth-domain-config-required";
pub const APP_NOT_AUTHORIZED: &str = "auth/app-not-authorized";
pub const CAPTCHA_CHECK_FAILED: &str = "auth/captcha-check-failed";
pub const CODE_EXPIRED: &str = "auth/code-expired";
pub const CONFIGURATION_NOT_FOUND: &str = "auth/configuration-not-found";
pub const CREDENTIAL_ALREADY_IN_USE: &str = "auth/credential-already-in-use";
pub const EMAIL_CHANGE_NEEDS_VERIFICATION: &str = "auth/email-change-needs-verification";
pub const EXPIRED_ACTION_CODE: &str = "auth/expired-action-code";
pub const INVALID_ACTION_CODE: &str = "auth/invalid-action-code";
pub const INVALID_APP_CREDENTIAL: &str = "auth/invalid-app-credential";
pub const INVALID_CONTINUE_URI: &str = "auth/invalid-continue-uri";
pub const INVALID_DYNAMIC_LINK_DOMAIN: &str = "auth/invalid-dynamic-link-domain";
pub const INVALID_EMULATOR_SCHEME: &str = "auth/invalid-emulator-scheme";
pub const INVALID_HOSTING_LINK_DOMAIN: &str = "auth/invalid-hosting-link-domain";
pub const INVALID_MULTI_FACTOR_SESSION: &str = "auth/invalid-multi-factor-session";
pub const INVALID_MESSAGE_PAYLOAD: &str = "auth/invalid-message-payload";
pub const INVALID_PHONE_NUMBER: &str = "auth/invalid-phone-number";
pub const INVALID_PROVIDER_ID: &str = "auth/invalid-provider-id";
pub const INVALID_RECAPTCHA_ACTION: &str = "auth/invalid-recaptcha-action";
pub const INVALID_RECAPTCHA_TOKEN: &str = "auth/invalid-recaptcha-token";
pub const INVALID_RECIPIENT_EMAIL: &str = "auth/invalid-recipient-email";
pub const INVALID_SENDER: &str = "auth/invalid-sender";
pub const INVALID_TENANT_ID: &str = "auth/invalid-tenant-id";
pub const INVALID_USER_TOKEN: &str = "auth/invalid-user-token";
pub const INVALID_VERIFICATION_CODE: &str = "auth/invalid-verification-code";
pub const INVALID_VERIFICATION_ID: &str = "auth/invalid-verification-id";
pub const LOGIN_BLOCKED: &str = "auth/login-blocked";
pub const MISSING_ANDROID_PACKAGE_NAME: &str = "auth/missing-android-pkg-name";
pub const MISSING_APP_CREDENTIAL: &str = "auth/missing-app-credential";
pub const MISSING_CONTINUE_URI: &str = "auth/missing-continue-uri";
pub const MISSING_EMAIL: &str = "auth/missing-email";
pub const MISSING_IOS_BUNDLE_ID: &str = "auth/missing-ios-bundle-id";
pub const MISSING_MULTI_FACTOR_INFO: &str = "auth/missing-multi-factor-info";
pub const MISSING_MULTI_FACTOR_SESSION: &str = "auth/missing-multi-factor-session";
pub const MISSING_OR_INVALID_NONCE: &str = "auth/missing-or-invalid-nonce";
pub const MISSING_PASSWORD: &str = "auth/missing-password";
pub const MISSING_PHONE_NUMBER: &str = "auth/missing-phone-number";
pub const MISSING_RECAPTCHA_TOKEN: &str = "auth/missing-recaptcha-token";
pub const MISSING_VERIFICATION_CODE: &str = "auth/missing-verification-code";
pub const MISSING_VERIFICATION_ID: &str = "auth/missing-verification-id";
pub const MULTI_FACTOR_AUTH_REQUIRED: &str = "auth/multi-factor-auth-required";
pub const MULTI_FACTOR_INFO_NOT_FOUND: &str = "auth/multi-factor-info-not-found";
pub const NO_SUCH_PROVIDER: &str = "auth/no-such-provider";
pub const PASSWORD_DOES_NOT_MEET_REQUIREMENTS: &str = "auth/password-does-not-meet-requirements";
pub const PROVIDER_ALREADY_LINKED: &str = "auth/provider-already-linked";
pub const QUOTA_EXCEEDED: &str = "auth/quota-exceeded";
pub const RECAPTCHA_NOT_ENABLED: &str = "auth/recaptcha-not-enabled";
pub const REQUIRES_RECENT_LOGIN: &str = "auth/requires-recent-login";
pub const SECOND_FACTOR_ALREADY_IN_USE: &str = "auth/second-factor-already-in-use";
pub const SECOND_FACTOR_LIMIT_EXCEEDED: &str = "auth/second-factor-limit-exceeded";
pub const TENANT_ID_MISMATCH: &str = "auth/tenant-id-mismatch";
pub const UNAUTHORIZED_CONTINUE_URI: &str = "auth/unauthorized-continue-uri";
pub const UNSUPPORTED_FIRST_FACTOR: &str = "auth/unsupported-first-factor";
pub const UNSUPPORTED_TENANT_OPERATION: &str = "auth/unsupported-tenant-operation";
pub const UNVERIFIED_EMAIL: &str = "auth/unverified-email";
pub const USER_MISMATCH: &str = "auth/user-mismatch";

const WIRE: &[(&str, &str, &str)] = &[
    (
        "EMAIL_EXISTS",
        EMAIL_ALREADY_IN_USE,
        "that email is already registered; sign in instead",
    ),
    (
        "EMAIL_NOT_FOUND",
        USER_NOT_FOUND,
        "no account with that email",
    ),
    (
        "USER_NOT_FOUND",
        USER_NOT_FOUND,
        "no such account on the server",
    ),
    (
        "INVALID_PASSWORD",
        WRONG_PASSWORD,
        "that password is wrong for the account",
    ),
    (
        "INVALID_LOGIN_CREDENTIALS",
        INVALID_CREDENTIAL,
        "the server rejected those credentials",
    ),
    (
        "INVALID_IDP_RESPONSE",
        INVALID_CREDENTIAL,
        "the server rejected those credentials",
    ),
    (
        "INVALID_CREDENTIAL_OR_PROVIDER_ID",
        INVALID_CREDENTIAL,
        "the server rejected those credentials",
    ),
    (
        "INVALID_PENDING_TOKEN",
        INVALID_CREDENTIAL,
        "the server rejected those credentials",
    ),
    (
        "INVALID_TEMPORARY_PROOF",
        INVALID_CREDENTIAL,
        "the server rejected those credentials",
    ),
    (
        "INVALID_EMAIL",
        INVALID_EMAIL,
        "that email is not a valid address",
    ),
    (
        "INVALID_IDENTIFIER",
        INVALID_EMAIL,
        "that email is not a valid address",
    ),
    ("MISSING_EMAIL", MISSING_EMAIL, "the request needs an email"),
    (
        "MISSING_PASSWORD",
        MISSING_PASSWORD,
        "the request needs a password",
    ),
    ("WEAK_PASSWORD", WEAK_PASSWORD, "that password is too weak"),
    (
        "PASSWORD_DOES_NOT_MEET_REQUIREMENTS",
        PASSWORD_DOES_NOT_MEET_REQUIREMENTS,
        "that password does not meet the project's policy",
    ),
    ("USER_DISABLED", USER_DISABLED, "that account is disabled"),
    (
        "OPERATION_NOT_ALLOWED",
        OPERATION_NOT_ALLOWED,
        "the sign-in provider is not enabled for this project",
    ),
    (
        "PASSWORD_LOGIN_DISABLED",
        OPERATION_NOT_ALLOWED,
        "the sign-in provider is not enabled for this project",
    ),
    (
        "TOO_MANY_ATTEMPTS_TRY_LATER",
        TOO_MANY_REQUESTS,
        "too many attempts from this client; try again later",
    ),
    (
        "RESET_PASSWORD_EXCEED_LIMIT",
        TOO_MANY_REQUESTS,
        "too many attempts from this client; try again later",
    ),
    (
        "QUOTA_EXCEEDED",
        QUOTA_EXCEEDED,
        "the project's quota for this operation is used up",
    ),
    (
        "INVALID_CUSTOM_TOKEN",
        INVALID_CUSTOM_TOKEN,
        "the server did not accept that token",
    ),
    (
        "MISSING_CUSTOM_TOKEN",
        INVALID_CUSTOM_TOKEN,
        "the server did not accept that token",
    ),
    (
        "CREDENTIAL_MISMATCH",
        CUSTOM_TOKEN_MISMATCH,
        "that token was minted for another project",
    ),
    (
        "INVALID_REFRESH_TOKEN",
        INVALID_REFRESH_TOKEN,
        "the refresh token is not one this project issued",
    ),
    (
        "INVALID_GRANT_TYPE",
        INVALID_REFRESH_TOKEN,
        "the refresh token is not one this project issued",
    ),
    (
        "MISSING_REFRESH_TOKEN",
        INVALID_REFRESH_TOKEN,
        "the refresh token is not one this project issued",
    ),
    (
        "TOKEN_EXPIRED",
        USER_TOKEN_EXPIRED,
        "the session expired server-side; sign in again",
    ),
    (
        "INVALID_ID_TOKEN",
        INVALID_USER_TOKEN,
        "the server does not accept this session's token",
    ),
    (
        "MISSING_ID_TOKEN",
        INVALID_USER_TOKEN,
        "the server does not accept this session's token",
    ),
    (
        "CREDENTIAL_TOO_OLD_LOGIN_AGAIN",
        REQUIRES_RECENT_LOGIN,
        "this needs a recent sign-in; reauthenticate first",
    ),
    (
        "FEDERATED_USER_ID_ALREADY_LINKED",
        CREDENTIAL_ALREADY_IN_USE,
        "that credential belongs to another account",
    ),
    (
        "PHONE_NUMBER_EXISTS",
        CREDENTIAL_ALREADY_IN_USE,
        "that phone number belongs to another account",
    ),
    (
        "PROVIDER_ALREADY_LINKED",
        PROVIDER_ALREADY_LINKED,
        "the account already has that provider",
    ),
    (
        "NO_SUCH_PROVIDER",
        NO_SUCH_PROVIDER,
        "the account does not have that provider",
    ),
    (
        "PROJECT_NUMBER_MISMATCH",
        PROJECT_NOT_FOUND,
        "the API key names another project",
    ),
    (
        "PROJECT_NOT_FOUND",
        PROJECT_NOT_FOUND,
        "the project does not exist",
    ),
    (
        "INVALID_API_KEY",
        INVALID_API_KEY,
        "the API key is not valid",
    ),
    (
        "CONFIGURATION_NOT_FOUND",
        CONFIGURATION_NOT_FOUND,
        "Authentication is not set up for this project",
    ),
    (
        "ADMIN_ONLY_OPERATION",
        ADMIN_RESTRICTED_OPERATION,
        "only an administrator may do this",
    ),
    (
        "EXPIRED_OOB_CODE",
        EXPIRED_ACTION_CODE,
        "that action code has expired",
    ),
    (
        "INVALID_OOB_CODE",
        INVALID_ACTION_CODE,
        "that action code is wrong or already used",
    ),
    (
        "MISSING_OOB_CODE",
        INVALID_ACTION_CODE,
        "that action code is wrong or already used",
    ),
    (
        "EMAIL_CHANGE_NEEDS_VERIFICATION",
        EMAIL_CHANGE_NEEDS_VERIFICATION,
        "a multi-factor account must verify its new email first",
    ),
    (
        "INVALID_MESSAGE_PAYLOAD",
        INVALID_MESSAGE_PAYLOAD,
        "the project's email template is not valid",
    ),
    (
        "INVALID_SENDER",
        INVALID_SENDER,
        "the project's email sender is not valid",
    ),
    (
        "INVALID_RECIPIENT_EMAIL",
        INVALID_RECIPIENT_EMAIL,
        "the email could not be sent to that address",
    ),
    (
        "MISSING_CONTINUE_URI",
        MISSING_CONTINUE_URI,
        "the request needs a continue URL",
    ),
    (
        "INVALID_CONTINUE_URI",
        INVALID_CONTINUE_URI,
        "the continue URL is not valid",
    ),
    (
        "UNAUTHORIZED_DOMAIN",
        UNAUTHORIZED_CONTINUE_URI,
        "the continue URL's domain is not authorized for this project",
    ),
    (
        "MISSING_ANDROID_PACKAGE_NAME",
        MISSING_ANDROID_PACKAGE_NAME,
        "the action code settings need an Android package name",
    ),
    (
        "MISSING_IOS_BUNDLE_ID",
        MISSING_IOS_BUNDLE_ID,
        "the action code settings need an iOS bundle id",
    ),
    (
        "INVALID_DYNAMIC_LINK_DOMAIN",
        INVALID_DYNAMIC_LINK_DOMAIN,
        "the dynamic link domain is not set up for this project",
    ),
    (
        "INVALID_HOSTING_LINK_DOMAIN",
        INVALID_HOSTING_LINK_DOMAIN,
        "the link domain is not set up for this project",
    ),
    (
        "INVALID_PHONE_NUMBER",
        INVALID_PHONE_NUMBER,
        "that phone number is not valid",
    ),
    (
        "MISSING_PHONE_NUMBER",
        MISSING_PHONE_NUMBER,
        "the request needs a phone number",
    ),
    (
        "INVALID_CODE",
        INVALID_VERIFICATION_CODE,
        "that code is wrong",
    ),
    (
        "MISSING_CODE",
        MISSING_VERIFICATION_CODE,
        "the request needs a verification code",
    ),
    (
        "INVALID_SESSION_INFO",
        INVALID_VERIFICATION_ID,
        "that verification id is not valid",
    ),
    (
        "MISSING_SESSION_INFO",
        MISSING_VERIFICATION_ID,
        "the request needs a verification id",
    ),
    (
        "SESSION_EXPIRED",
        CODE_EXPIRED,
        "that code has expired; send a new one",
    ),
    (
        "CAPTCHA_CHECK_FAILED",
        CAPTCHA_CHECK_FAILED,
        "the reCAPTCHA check failed",
    ),
    (
        "MISSING_RECAPTCHA_TOKEN",
        MISSING_RECAPTCHA_TOKEN,
        "the project requires a reCAPTCHA token for this",
    ),
    (
        "INVALID_RECAPTCHA_TOKEN",
        INVALID_RECAPTCHA_TOKEN,
        "the reCAPTCHA token is not valid",
    ),
    (
        "INVALID_RECAPTCHA_ACTION",
        INVALID_RECAPTCHA_ACTION,
        "the reCAPTCHA token is for another action",
    ),
    (
        "RECAPTCHA_NOT_ENABLED",
        RECAPTCHA_NOT_ENABLED,
        "reCAPTCHA is not enabled for this project",
    ),
    (
        "INVALID_APP_CREDENTIAL",
        INVALID_APP_CREDENTIAL,
        "the app verification is not valid",
    ),
    (
        "MISSING_APP_CREDENTIAL",
        MISSING_APP_CREDENTIAL,
        "the request needs an app verification",
    ),
    (
        "INVALID_APP_ID",
        APP_NOT_AUTHORIZED,
        "this app may not use the project",
    ),
    (
        "APP_NOT_AUTHORIZED",
        APP_NOT_AUTHORIZED,
        "this app may not use the project",
    ),
    (
        "INVALID_CERT_HASH",
        APP_NOT_AUTHORIZED,
        "this app may not use the project",
    ),
    (
        "INVALID_PROVIDER_ID",
        INVALID_PROVIDER_ID,
        "that provider id is not valid",
    ),
    (
        "MISSING_OR_INVALID_NONCE",
        MISSING_OR_INVALID_NONCE,
        "the nonce does not match the ID token",
    ),
    (
        "INVALID_TENANT_ID",
        INVALID_TENANT_ID,
        "that tenant does not exist",
    ),
    (
        "TENANT_NOT_FOUND",
        INVALID_TENANT_ID,
        "that tenant does not exist",
    ),
    (
        "TENANT_ID_MISMATCH",
        TENANT_ID_MISMATCH,
        "that session belongs to another tenant",
    ),
    (
        "UNSUPPORTED_TENANT_OPERATION",
        UNSUPPORTED_TENANT_OPERATION,
        "a tenant cannot do this",
    ),
    (
        "BLOCKING_FUNCTION_ERROR_RESPONSE",
        INTERNAL_ERROR,
        "a blocking function refused the request",
    ),
    (
        "MFA_ENROLLMENT_NOT_FOUND",
        MULTI_FACTOR_INFO_NOT_FOUND,
        "the account has no such second factor",
    ),
    (
        "MISSING_MFA_ENROLLMENT_ID",
        MISSING_MULTI_FACTOR_INFO,
        "the request names no second factor",
    ),
    (
        "MISSING_MFA_PENDING_CREDENTIAL",
        MISSING_MULTI_FACTOR_SESSION,
        "the request has no multi-factor session",
    ),
    (
        "INVALID_MFA_PENDING_CREDENTIAL",
        INVALID_MULTI_FACTOR_SESSION,
        "the multi-factor session is not valid",
    ),
    (
        "SECOND_FACTOR_EXISTS",
        SECOND_FACTOR_ALREADY_IN_USE,
        "that second factor is already enrolled",
    ),
    (
        "SECOND_FACTOR_LIMIT_EXCEEDED",
        SECOND_FACTOR_LIMIT_EXCEEDED,
        "the account has too many second factors",
    ),
    (
        "UNSUPPORTED_FIRST_FACTOR",
        UNSUPPORTED_FIRST_FACTOR,
        "this sign-in method cannot have a second factor",
    ),
    (
        "UNVERIFIED_EMAIL",
        UNVERIFIED_EMAIL,
        "verify the account's email first",
    ),
];

pub(crate) fn is_session_lost(code: &str) -> bool {
    is_session_refused(code) || code == INVALID_REFRESH_TOKEN || code == USER_NOT_FOUND
}

pub(crate) fn is_session_refused(code: &str) -> bool {
    code == USER_TOKEN_EXPIRED || code == USER_DISABLED
}

pub(crate) fn wire_error(status: u16, message: &str) -> FirebaseError {
    let wire = message.split(':').next().unwrap_or(message).trim();
    if let Some((_, code, human)) = WIRE.iter().find(|(known, _, _)| *known == wire) {
        return FirebaseError::new(code, format!("{human} ({wire})"));
    }
    if message.starts_with("API key not valid") || message.starts_with("API key expired") {
        return FirebaseError::new(INVALID_API_KEY, "the API key is not valid");
    }
    let named = wire.starts_with(|c: char| c.is_ascii_uppercase())
        && wire
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    let shown = if named {
        format!(" ({wire})")
    } else {
        String::new()
    };
    if status >= 500 {
        return FirebaseError::new(INTERNAL_ERROR, format!("the auth server failed{shown}"));
    }
    FirebaseError::new(
        REQUEST_FAILED,
        format!("the auth server refused the request{shown}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_wire_code_maps_to_the_code_of_the_shared_vectors() {
        let vectors: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../contract/engine-vectors/auth/errors.json"
        ))
        .unwrap();
        assert!(vectors.len() > 80);
        for vector in vectors {
            let status = vector["status"].as_u64().unwrap() as u16;
            let error = wire_error(status, vector["message"].as_str().unwrap());
            assert_eq!(error.code, vector["code"].as_str().unwrap(), "{vector}");
            assert_eq!(error.message, vector["text"].as_str().unwrap(), "{vector}");
        }
    }

    #[test]
    fn only_the_lost_session_codes_sign_the_user_out() {
        for code in [
            USER_TOKEN_EXPIRED,
            USER_DISABLED,
            INVALID_REFRESH_TOKEN,
            USER_NOT_FOUND,
        ] {
            assert!(is_session_lost(code), "{code}");
        }
        for code in [WRONG_PASSWORD, INVALID_CREDENTIAL, "core/network"] {
            assert!(!is_session_lost(code), "{code}");
        }
    }
}
