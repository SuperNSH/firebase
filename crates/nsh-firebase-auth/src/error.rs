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

pub(crate) fn is_session_lost(code: &str) -> bool {
    code == USER_TOKEN_EXPIRED || code == INVALID_REFRESH_TOKEN || code == USER_NOT_FOUND
}

pub(crate) fn wire_error(status: u16, message: &str) -> FirebaseError {
    let wire = message.split(" : ").next().unwrap_or(message).trim();
    let (code, human) = match wire {
        "EMAIL_EXISTS" => (
            EMAIL_ALREADY_IN_USE,
            "that email is already registered; sign in instead",
        ),
        "EMAIL_NOT_FOUND" => (USER_NOT_FOUND, "no account with that email"),
        "USER_NOT_FOUND" => (USER_NOT_FOUND, "no such account on the server"),
        "INVALID_PASSWORD" => (WRONG_PASSWORD, "that password is wrong for the account"),
        "INVALID_LOGIN_CREDENTIALS" | "INVALID_IDP_RESPONSE" => {
            (INVALID_CREDENTIAL, "the server rejected those credentials")
        }
        "INVALID_EMAIL" => (INVALID_EMAIL, "that email is not a valid address"),
        "WEAK_PASSWORD" => (WEAK_PASSWORD, "that password is too weak"),
        "USER_DISABLED" => (USER_DISABLED, "that account is disabled"),
        "OPERATION_NOT_ALLOWED" => (
            OPERATION_NOT_ALLOWED,
            "the sign-in provider is not enabled for this project",
        ),
        "TOO_MANY_ATTEMPTS_TRY_LATER" => (
            TOO_MANY_REQUESTS,
            "too many attempts from this client; try again later",
        ),
        "INVALID_CUSTOM_TOKEN" => (INVALID_CUSTOM_TOKEN, "the server did not accept that token"),
        "CREDENTIAL_MISMATCH" => (
            CUSTOM_TOKEN_MISMATCH,
            "that token was minted for another project",
        ),
        "INVALID_REFRESH_TOKEN" | "INVALID_GRANT_TYPE" | "MISSING_REFRESH_TOKEN" => (
            INVALID_REFRESH_TOKEN,
            "the refresh token is not one this project issued",
        ),
        "TOKEN_EXPIRED" => (
            USER_TOKEN_EXPIRED,
            "the session expired server-side; sign in again",
        ),
        "PROJECT_NUMBER_MISMATCH" => (PROJECT_NOT_FOUND, "the API key names another project"),
        "INVALID_API_KEY" => (INVALID_API_KEY, "the API key is not valid"),
        _ if status >= 500 => (INTERNAL_ERROR, "the auth server failed"),
        _ => (REQUEST_FAILED, message),
    };
    FirebaseError::new(code, format!("{human} ({wire})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_codes_map_to_their_stable_codes() {
        let cases = [
            ("EMAIL_EXISTS", EMAIL_ALREADY_IN_USE),
            ("EMAIL_NOT_FOUND", USER_NOT_FOUND),
            ("USER_NOT_FOUND", USER_NOT_FOUND),
            ("INVALID_PASSWORD", WRONG_PASSWORD),
            ("INVALID_LOGIN_CREDENTIALS", INVALID_CREDENTIAL),
            ("INVALID_EMAIL", INVALID_EMAIL),
            ("USER_DISABLED", USER_DISABLED),
            ("OPERATION_NOT_ALLOWED", OPERATION_NOT_ALLOWED),
            ("TOO_MANY_ATTEMPTS_TRY_LATER", TOO_MANY_REQUESTS),
            ("INVALID_CUSTOM_TOKEN", INVALID_CUSTOM_TOKEN),
            ("CREDENTIAL_MISMATCH", CUSTOM_TOKEN_MISMATCH),
            ("INVALID_REFRESH_TOKEN", INVALID_REFRESH_TOKEN),
            ("MISSING_REFRESH_TOKEN", INVALID_REFRESH_TOKEN),
            ("TOKEN_EXPIRED", USER_TOKEN_EXPIRED),
            ("PROJECT_NUMBER_MISMATCH", PROJECT_NOT_FOUND),
            ("INVALID_API_KEY", INVALID_API_KEY),
        ];
        for (wire, stable) in cases {
            let error = wire_error(400, wire);
            assert_eq!(error.code, stable, "{wire} must map to {stable}");
            assert!(error.message.contains(wire), "{wire} must be visible");
        }
    }

    #[test]
    fn a_wire_code_with_a_human_part_keeps_only_the_code() {
        let error = wire_error(
            400,
            "WEAK_PASSWORD : Password should be at least 6 characters",
        );
        assert_eq!(error.code, WEAK_PASSWORD);
        assert!(error.message.contains("WEAK_PASSWORD"));
    }

    #[test]
    fn a_server_failure_is_internal_and_an_unknown_4xx_keeps_its_message() {
        assert_eq!(wire_error(503, "").code, INTERNAL_ERROR);
        let odd = wire_error(400, "SOMETHING_NEW");
        assert_eq!(odd.code, REQUEST_FAILED);
        assert!(odd.message.contains("SOMETHING_NEW"));
    }

    #[test]
    fn only_the_lost_session_codes_sign_the_user_out() {
        assert!(is_session_lost(USER_TOKEN_EXPIRED));
        assert!(is_session_lost(INVALID_REFRESH_TOKEN));
        assert!(is_session_lost(USER_NOT_FOUND));
        assert!(!is_session_lost(USER_DISABLED));
        assert!(!is_session_lost("core/network"));
    }
}
