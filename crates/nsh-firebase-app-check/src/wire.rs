use nsh_core::platform::HttpRequest;
use nsh_firebase_core::{FirebaseError, FirebaseOptions, join_url};
use serde_json::{Map, Value as JsonValue};

use crate::error::invalid_response;

pub const APP_CHECK_BASE: &str = "https://firebaseappcheck.googleapis.com/v1";

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct TokenReply {
    pub token: String,
    pub ttl_ms: u64,
}

#[derive(Clone, Copy)]
pub(crate) enum Claim<'a> {
    Debug(&'a str),
    ReCaptchaV3(&'a str),
    ReCaptchaEnterprise(&'a str),
}

impl<'a> Claim<'a> {
    fn parts(self) -> (&'static str, &'static str, &'a str) {
        match self {
            Self::Debug(token) => ("exchangeDebugToken", "debug_token", token),
            Self::ReCaptchaV3(token) => ("exchangeRecaptchaV3Token", "recaptcha_v3_token", token),
            Self::ReCaptchaEnterprise(token) => (
                "exchangeRecaptchaEnterpriseToken",
                "recaptcha_enterprise_token",
                token,
            ),
        }
    }
}

pub(crate) fn exchange_request(
    base: &str,
    options: &FirebaseOptions,
    claim: Claim<'_>,
    limited_use: bool,
) -> HttpRequest {
    let (method, field, token) = claim.parts();
    let path = format!(
        "projects/{}/apps/{}:{method}",
        options.project_id, options.app_id
    );
    let url = format!("{}?key={}", join_url(base, &path), options.api_key);
    let mut body = Map::new();
    body.insert(field.to_owned(), token.into());
    if limited_use {
        body.insert("limited_use".to_owned(), true.into());
    }
    HttpRequest::post(url, JsonValue::Object(body).to_string().into_bytes())
        .header("Content-Type", "application/json")
}

pub(crate) fn parse_token_reply(body: &str) -> Result<TokenReply, FirebaseError> {
    let reply: JsonValue =
        serde_json::from_str(body).map_err(|_| invalid_response("the reply is not JSON"))?;
    let token = reply
        .get("token")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| invalid_response("the reply has no token"))?
        .to_owned();
    let ttl = reply
        .get("ttl")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| {
            invalid_response(r#"the reply has no ttl (a Protobuf Duration like "1800s")"#)
        })?;
    let ttl_ms = parse_ttl_ms(ttl).ok_or_else(|| {
        invalid_response(r#"the reply has no usable ttl (a Protobuf Duration like "1800s")"#)
    })?;
    Ok(TokenReply { token, ttl_ms })
}

pub(crate) fn parse_ttl_ms(ttl: &str) -> Option<u64> {
    let secs = ttl.strip_suffix('s')?;
    if secs.is_empty()
        || !secs
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        return None;
    }
    let value = secs.parse::<f64>().ok()?;
    (value.is_finite() && value >= 0.0).then_some((value * 1000.0) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::INVALID_RESPONSE;
    use nsh_core::platform::HttpBody;
    use serde_json::json;

    const BASE: &str = "https://firebaseappcheck.googleapis.com/v1";

    fn request(base: &str, claim: Claim<'_>, limited_use: bool) -> (String, JsonValue) {
        let request = exchange_request(base, &FirebaseOptions::demo(), claim, limited_use);
        assert_eq!(request.method, "POST");
        assert_eq!(
            request.headers,
            vec![("Content-Type".to_owned(), "application/json".to_owned())]
        );
        let HttpBody::Bytes(body) = request.body else {
            panic!("the exchange carries bytes");
        };
        (request.url, serde_json::from_slice(&body).unwrap())
    }

    #[test]
    fn the_exchange_url_sits_under_the_base_with_the_api_key() {
        let (url, _) = request(BASE, Claim::Debug("secret-1"), false);
        assert_eq!(
            url,
            "https://firebaseappcheck.googleapis.com/v1/projects/demo-nsh/apps/1:000000000000:web:demo-nsh:exchangeDebugToken?key=demo-nsh-fake-api-key"
        );
        let (url, _) = request("http://127.0.0.1:19191/v1/", Claim::ReCaptchaV3("t"), false);
        assert!(url.starts_with("http://127.0.0.1:19191/v1/projects/demo-nsh/apps/"));
        assert!(url.contains(":exchangeRecaptchaV3Token?key="));
        let (url, _) = request(BASE, Claim::ReCaptchaEnterprise("t"), false);
        assert!(url.contains(":exchangeRecaptchaEnterpriseToken?key="));
    }

    #[test]
    fn the_exchange_body_carries_its_claim_and_the_limited_use() {
        let (_, body) = request(BASE, Claim::Debug("secret-1"), false);
        assert_eq!(body, json!({ "debug_token": "secret-1" }));
        let (_, body) = request(BASE, Claim::ReCaptchaV3("t"), false);
        assert_eq!(body, json!({ "recaptcha_v3_token": "t" }));
        let (_, body) = request(BASE, Claim::ReCaptchaEnterprise("t"), true);
        assert_eq!(
            body,
            json!({ "recaptcha_enterprise_token": "t", "limited_use": true })
        );
    }

    #[test]
    fn a_token_reply_parses_with_its_ttl() {
        let reply = parse_token_reply(r#"{"token":"tok-1","ttl":"1800s"}"#).unwrap();
        assert_eq!(reply.token, "tok-1");
        assert_eq!(reply.ttl_ms, 1_800_000);
        let zero = parse_token_reply(r#"{"token":"tok","ttl":"0s"}"#).unwrap();
        assert_eq!(zero.ttl_ms, 0);
        let fractional = parse_token_reply(r#"{"token":"tok","ttl":"1.5s"}"#).unwrap();
        assert_eq!(fractional.ttl_ms, 1_500);
    }

    #[test]
    fn a_reply_without_a_token_or_a_usable_ttl_is_an_invalid_response() {
        let no_token = parse_token_reply(r#"{"ttl":"1800s"}"#).unwrap_err();
        assert_eq!(no_token.code, INVALID_RESPONSE);
        let no_ttl = parse_token_reply(r#"{"token":"tok"}"#).unwrap_err();
        assert_eq!(no_ttl.code, INVALID_RESPONSE);
        let not_json = parse_token_reply("<html>").unwrap_err();
        assert_eq!(not_json.code, INVALID_RESPONSE);
        let number_ttl = parse_token_reply(r#"{"token":"tok","ttl":1800}"#).unwrap_err();
        assert_eq!(number_ttl.code, INVALID_RESPONSE);
    }

    #[test]
    fn ttl_parsing_takes_only_the_duration_format() {
        assert_eq!(parse_ttl_ms("1800s"), Some(1_800_000));
        assert_eq!(parse_ttl_ms("0s"), Some(0));
        assert_eq!(parse_ttl_ms("1800"), None);
        assert_eq!(parse_ttl_ms("s"), None);
        assert_eq!(parse_ttl_ms("soon"), None);
        assert_eq!(parse_ttl_ms(""), None);
        assert_eq!(parse_ttl_ms("-5s"), None);
    }
}
