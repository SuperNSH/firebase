use nsh_firebase_core::{
    WireCall, random_bytes,
    wire_gen::{AuthProviderSignIn, AuthProviderSignInArgs},
};
use serde_json::{Value as JsonValue, json};
use sha2::{Digest, Sha256};
use url::Url;

use crate::{
    bridge::{NativeError, Reply, arguments},
    oauth::AuthSessionRequest,
    session,
};

const AUTH_TYPE: &str = "signInWithRedirect";
const REFUSALS: [&str; 3] = [
    "auth/operation-not-allowed",
    "auth/unauthorized-domain",
    "auth/invalid-credential",
];
const CANCELLATIONS: [&str; 3] = [
    "auth/user-cancelled",
    "auth/popup-closed-by-user",
    "auth/redirect-cancelled-by-user",
];

struct Attempt {
    session_id: String,
    event_id: String,
    scheme: String,
    url: String,
}

impl Attempt {
    fn new(
        args: &AuthProviderSignInArgs,
        session_id: String,
        event_id: String,
    ) -> Result<Self, NativeError> {
        let required = [
            &args.provider_id,
            &args.api_key,
            &args.auth_domain,
            &args.app_id,
        ];
        if required.iter().any(|value| value.is_empty()) {
            return Err(NativeError::invalid(
                "providerSignIn needs providerId, apiKey, authDomain and appId",
            ));
        }
        let handler = match &args.emulator {
            Some(emulator) => format!("http://{emulator}/emulator/auth/handler"),
            None => format!("https://{}/__/auth/handler", args.auth_domain),
        };
        let mut url = Url::parse(&handler)
            .map_err(|_| NativeError::invalid("authDomain is not a host name"))?;
        let expected = args.emulator.as_deref().unwrap_or(&args.auth_domain);
        let port = url
            .port()
            .map(|port| format!(":{port}"))
            .unwrap_or_default();
        let actual = format!("{}{port}", url.host_str().unwrap_or_default());
        if !expected.eq_ignore_ascii_case(&actual) || !url.username().is_empty() {
            return Err(NativeError::invalid("authDomain is not a host name"));
        }
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("apiKey", &args.api_key)
                .append_pair("authType", AUTH_TYPE)
                .append_pair("ibi", app_identifier(args))
                .append_pair("sessionId", &sha256_hex(&session_id))
                .append_pair("v", concat!("nsh-firebase/", env!("CARGO_PKG_VERSION")))
                .append_pair("eventId", &event_id)
                .append_pair("providerId", &args.provider_id)
                .append_pair("appId", &args.app_id);
            if let Some(tenant) = &args.tenant_id {
                query.append_pair("tid", tenant);
            }
            if let Some(scopes) = args.scopes.as_ref().filter(|scopes| !scopes.is_empty()) {
                query.append_pair("scopes", &scopes.join(","));
            }
            if let Some(parameters) = args
                .custom_parameters
                .as_ref()
                .filter(|parameters| parameters.as_object().is_some_and(|map| !map.is_empty()))
            {
                query.append_pair("customParameters", &parameters.to_string());
            }
            if let Some(language) = &args.language_code {
                query.append_pair("hl", language);
            }
        }
        Ok(Self {
            scheme: format!("app-{}", args.app_id.replace(':', "-")),
            url: url.into(),
            session_id,
            event_id,
        })
    }

    fn answer(&self, returned: &str) -> Reply {
        let stray = || {
            NativeError::new(
                "auth/internal-error",
                "the sign-in page answered for another request",
            )
        };
        let callback = Url::parse(returned).map_err(|_| stray())?;
        if callback.host_str() != Some("firebaseauth") || callback.path() != "/link" {
            return Err(stray());
        }
        let deep_link = parameter(&callback, "deep_link_id")
            .and_then(|link| Url::parse(&link).ok())
            .ok_or_else(stray)?;
        if parameter(&deep_link, "authType").as_deref() != Some(AUTH_TYPE)
            || parameter(&deep_link, "eventId").as_deref() != Some(self.event_id.as_str())
        {
            return Err(stray());
        }
        if let Some(link) = parameter(&deep_link, "link") {
            return Ok(json!({ "requestUri": link, "sessionId": self.session_id }).to_string());
        }
        Err(refusal(parameter(&deep_link, "firebaseError")))
    }
}

fn app_identifier(args: &AuthProviderSignInArgs) -> &str {
    args.bundle_id
        .as_deref()
        .filter(|id| !id.is_empty())
        .unwrap_or(&args.app_id)
}

fn parameter(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

fn refusal(error: Option<String>) -> NativeError {
    let error: JsonValue = error
        .and_then(|error| serde_json::from_str(&error).ok())
        .unwrap_or_default();
    let code = error["code"].as_str().unwrap_or_default();
    if CANCELLATIONS.contains(&code) {
        return NativeError::new("core/cancelled", "the sign-in was cancelled");
    }
    let code = REFUSALS
        .iter()
        .find(|known| **known == code)
        .copied()
        .unwrap_or("auth/internal-error");
    NativeError::new(code, "the sign-in page refused the request")
}

fn sha256_hex(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn random_id() -> String {
    let mut bytes = [0_u8; 32];
    random_bytes(&mut bytes);
    hex(&bytes)
}

pub(crate) async fn sign_in(json: String) -> Reply {
    let args: AuthProviderSignInArgs = arguments(AuthProviderSignIn::NAME, &json)?;
    let attempt = Attempt::new(&args, random_id(), random_id())?;
    session::require_registered(&attempt.scheme)?;
    let request = AuthSessionRequest::new(attempt.url.clone(), attempt.scheme.clone());
    let returned = session::authorize(request).await?;
    attempt.answer(&returned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args() -> AuthProviderSignInArgs {
        AuthProviderSignInArgs {
            provider_id: "github.com".to_owned(),
            api_key: "demo-nsh-fake-api-key".to_owned(),
            auth_domain: "demo-nsh.firebaseapp.com".to_owned(),
            app_id: "1:123456789012:ios:abc123def456".to_owned(),
            bundle_id: Some("dev.nsh.demo".to_owned()),
            scopes: Some(vec!["read:user".to_owned(), "user:email".to_owned()]),
            custom_parameters: Some(json!({ "prompt": "a b+c" })),
            ..AuthProviderSignInArgs::default()
        }
    }

    fn attempt() -> Attempt {
        Attempt::new(&args(), "abc".to_owned(), "event-1".to_owned()).unwrap()
    }

    fn callback(event: &str, rest: &[(&str, &str)]) -> String {
        let mut deep = Url::parse("https://demo-nsh.firebaseapp.com/__/auth/callback").unwrap();
        deep.query_pairs_mut()
            .append_pair("authType", AUTH_TYPE)
            .append_pair("eventId", event)
            .extend_pairs(rest);
        let mut url =
            Url::parse("app-1-123456789012-ios-abc123def456://firebaseauth/link").unwrap();
        url.query_pairs_mut()
            .append_pair("deep_link_id", deep.as_str());
        url.into()
    }

    #[test]
    fn the_page_is_asked_the_way_the_apple_sdk_asks_it() {
        let attempt = attempt();
        let url = Url::parse(&attempt.url).unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some("demo-nsh.firebaseapp.com"));
        assert_eq!(url.path(), "/__/auth/handler");
        assert_eq!(attempt.scheme, "app-1-123456789012-ios-abc123def456");
        let value = |name| parameter(&url, name);
        assert_eq!(value("authType").as_deref(), Some("signInWithRedirect"));
        assert_eq!(value("ibi").as_deref(), Some("dev.nsh.demo"));
        assert_eq!(
            value("sessionId").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(value("eventId").as_deref(), Some("event-1"));
        assert_eq!(value("scopes").as_deref(), Some("read:user,user:email"));
        assert_eq!(
            value("customParameters").as_deref(),
            Some(r#"{"prompt":"a b+c"}"#)
        );
        assert!(!attempt.url.contains("sessionId=abc&"));
    }

    #[test]
    fn the_page_is_given_an_app_identifier_without_a_bundle_id() {
        for bundle_id in [None, Some(String::new())] {
            let args = AuthProviderSignInArgs {
                bundle_id,
                ..args()
            };
            let attempt = Attempt::new(&args, "a".to_owned(), "b".to_owned()).unwrap();
            let url = Url::parse(&attempt.url).unwrap();
            assert_eq!(
                parameter(&url, "ibi").as_deref(),
                Some("1:123456789012:ios:abc123def456")
            );
        }
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    #[tokio::test]
    async fn a_scheme_this_computer_does_not_know_fails_before_the_browser_opens() {
        let json = serde_json::to_string(&AuthProviderSignInArgs {
            app_id: "1:000000000000:web:unclaimed".to_owned(),
            bundle_id: None,
            ..args()
        })
        .unwrap();
        let error = sign_in(json).await.unwrap_err();
        assert_eq!(error.code, "auth/missing-url-scheme");
        assert!(error.message.contains("app-1-000000000000-web-unclaimed"));
    }

    #[test]
    fn the_emulator_serves_its_own_handler() {
        let args = AuthProviderSignInArgs {
            emulator: Some("127.0.0.1:19099".to_owned()),
            ..args()
        };
        let attempt = Attempt::new(&args, "a".to_owned(), "b".to_owned()).unwrap();
        assert!(
            attempt
                .url
                .starts_with("http://127.0.0.1:19099/emulator/auth/handler?")
        );
    }

    #[test]
    fn an_auth_domain_that_is_not_a_host_is_refused() {
        for domain in ["evil.example/path", "user@evil.example", "a b", ""] {
            let args = AuthProviderSignInArgs {
                auth_domain: domain.to_owned(),
                ..args()
            };
            let refused = Attempt::new(&args, "a".to_owned(), "b".to_owned());
            assert_eq!(
                refused.err().unwrap().code,
                "core/invalid-argument",
                "{domain}"
            );
        }
    }

    #[test]
    fn only_the_answer_to_this_attempt_is_taken() {
        let attempt = attempt();
        let link = "https://demo-nsh.firebaseapp.com/__/auth/handler?code=fake&state=x";
        let reply = attempt
            .answer(&callback("event-1", &[("link", link)]))
            .unwrap();
        let reply: JsonValue = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["requestUri"], link);
        assert_eq!(reply["sessionId"], "abc");
        for stray in [
            callback("event-2", &[("link", link)]),
            callback("event-1", &[("link", link)]).replace("/link?", "/other?"),
            "app-1-123456789012-ios-abc123def456://firebaseauth/link".to_owned(),
        ] {
            assert_eq!(
                attempt.answer(&stray).unwrap_err().code,
                "auth/internal-error"
            );
        }
    }

    #[test]
    fn a_refusal_of_the_page_keeps_a_known_code() {
        let code = |sent: &str| {
            let error = json!({ "code": sent, "message": "secret" }).to_string();
            attempt()
                .answer(&callback("event-1", &[("firebaseError", &error)]))
                .unwrap_err()
        };
        assert_eq!(
            code("auth/unauthorized-domain").code,
            "auth/unauthorized-domain"
        );
        assert_eq!(code("auth/user-cancelled").code, "core/cancelled");
        assert_eq!(code("auth/anything-else").code, "auth/internal-error");
        assert!(!code("auth/unauthorized-domain").message.contains("secret"));
    }
}
