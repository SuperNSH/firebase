use nsh_firebase_core::FirebaseError;
use serde_json::Value as JsonValue;

use crate::error::INVALID_RESPONSE;

pub(crate) struct WireSession {
    pub id_token: String,
    pub refresh_token: String,
    pub expires_in_secs: u64,
    pub local_id: Option<String>,
    pub email: Option<String>,
}

pub(crate) fn refresh_form_body(refresh_token: &str) -> String {
    format!(
        "grant_type=refresh_token&refresh_token={}",
        form_encode(refresh_token)
    )
}

pub(crate) fn form_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub(crate) fn parse_reply(body: &str) -> Result<JsonValue, FirebaseError> {
    serde_json::from_str(body)
        .map_err(|_| FirebaseError::new(INVALID_RESPONSE, "the reply is not JSON"))
}

pub(crate) fn text_of(reply: &JsonValue, name: &str) -> Option<String> {
    reply
        .get(name)
        .and_then(JsonValue::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

pub(crate) fn list_of<'a>(reply: &'a JsonValue, name: &str) -> impl Iterator<Item = &'a JsonValue> {
    reply
        .get(name)
        .and_then(JsonValue::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item.is_object())
}

pub(crate) fn merged(mut base: JsonValue, over: JsonValue) -> JsonValue {
    if let (JsonValue::Object(base), JsonValue::Object(over)) = (&mut base, over) {
        base.extend(over);
    }
    base
}

pub(crate) fn parse_session(
    reply: &JsonValue,
    accept_access_token: bool,
) -> Result<WireSession, FirebaseError> {
    let string = |names: &[&str]| -> Option<&str> {
        names
            .iter()
            .find_map(|name| reply.get(*name))
            .and_then(JsonValue::as_str)
    };
    let id_token = string(&["idToken", "id_token"])
        .or_else(|| {
            accept_access_token
                .then(|| string(&["access_token"]))
                .flatten()
        })
        .ok_or_else(|| missing("idToken"))?
        .to_owned();
    let expires_in_secs = match string(&["expiresIn", "expires_in"]) {
        Some(text) => text.parse::<u64>().ok(),
        None => lifetime_of(&id_token),
    }
    .ok_or_else(|| missing("expiresIn (a number-as-string)"))?;
    Ok(WireSession {
        id_token,
        refresh_token: string(&["refreshToken", "refresh_token"])
            .unwrap_or_default()
            .to_owned(),
        expires_in_secs,
        local_id: string(&["localId", "local_id"]).map(str::to_owned),
        email: string(&["email"]).map(str::to_owned),
    })
}

pub(crate) fn missing(field: &str) -> FirebaseError {
    FirebaseError::new(INVALID_RESPONSE, format!("the reply has no usable {field}"))
}

fn lifetime_of(id_token: &str) -> Option<u64> {
    let claims = claims_of(id_token)?;
    let expires = claims.get("exp")?.as_u64()?;
    Some(expires.saturating_sub(claims.get("iat")?.as_u64()?))
}

pub(crate) fn claims_of(id_token: &str) -> Option<JsonValue> {
    let payload = id_token.split('.').nth(1)?;
    let claims: JsonValue = serde_json::from_slice(&base64url_decode(payload)?).ok()?;
    claims.is_object().then_some(claims)
}

pub(crate) fn firebase_claim(id_token: &str, name: &str) -> Option<String> {
    text_of(claims_of(id_token)?.get("firebase")?, name)
}

pub(crate) fn uid_from_id_token(id_token: &str) -> Option<String> {
    let claims = claims_of(id_token)?;
    claims
        .get("sub")
        .or_else(|| claims.get("user_id"))
        .and_then(JsonValue::as_str)
        .map(str::to_owned)
}

fn base64url_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let mut bits = 0_u32;
    let mut pending = 0_u32;
    for char in input.chars() {
        let value = match char {
            'A'..='Z' => char as u32 - 'A' as u32,
            'a'..='z' => char as u32 - 'a' as u32 + 26,
            '0'..='9' => char as u32 - '0' as u32 + 52,
            '-' => 62,
            '_' => 63,
            '=' => break,
            _ => return None,
        };
        bits = (bits << 6) | value;
        pending += 6;
        if pending >= 8 {
            pending -= 8;
            out.push((bits >> pending) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_session_reply(body: &str, accept: bool) -> Result<WireSession, FirebaseError> {
        parse_session(&parse_reply(body)?, accept)
    }

    fn refused(body: &str) -> String {
        parse_session_reply(body, false)
            .err()
            .expect("a reply no session can be read from")
            .code
    }

    #[test]
    fn refresh_requests_are_form_encoded() {
        assert_eq!(
            refresh_form_body("abc+123"),
            "grant_type=refresh_token&refresh_token=abc%2B123"
        );
    }

    #[test]
    fn form_encode_leaves_reserved_bytes_no_room() {
        assert_eq!(form_encode("aZ09-_"), "aZ09-_");
        assert_eq!(form_encode("a&b=c"), "a%26b%3Dc");
    }

    #[test]
    fn a_session_reply_parses_string_expires_in() {
        let session = parse_session_reply(
            r#"{"idToken":"t.token","refreshToken":"r","expiresIn":"3600","localId":"u1","email":"e@x.test"}"#,
            false,
        )
        .ok()
        .expect("a session");
        assert_eq!(session.id_token, "t.token");
        assert_eq!(session.refresh_token, "r");
        assert_eq!(session.expires_in_secs, 3600);
        assert_eq!(session.local_id.as_deref(), Some("u1"));
        assert_eq!(session.email.as_deref(), Some("e@x.test"));
    }

    #[test]
    fn a_refresh_reply_may_carry_access_token_and_no_local_id() {
        let session = parse_session_reply(
            r#"{"access_token":"at","expires_in":"3600","refresh_token":"r2","user_id":"u2"}"#,
            true,
        )
        .ok()
        .expect("a session");
        assert_eq!(session.id_token, "at");
        assert_eq!(session.refresh_token, "r2");
        assert_eq!(session.expires_in_secs, 3600);
        assert_eq!(session.local_id, None);
    }

    #[test]
    fn a_reply_without_a_token_or_expiry_is_an_invalid_response() {
        assert_eq!(refused(r#"{"expiresIn":"3600"}"#), INVALID_RESPONSE);
        assert_eq!(
            refused(r#"{"idToken":"t","expiresIn":3600}"#),
            INVALID_RESPONSE
        );
        assert_eq!(refused("<html>"), INVALID_RESPONSE);
    }

    #[test]
    fn a_reply_without_an_expiry_lasts_as_long_as_its_token() {
        let claims = base64url_no_pad(br#"{"sub":"u1","iat":1000,"exp":4600}"#);
        let body = format!(r#"{{"idToken":"header.{claims}.signature"}}"#);
        let session = parse_session_reply(&body, false).ok().expect("a session");
        assert_eq!(session.expires_in_secs, 3600);
    }

    #[test]
    fn uid_reads_sub_from_a_base64url_payload() {
        let token = format!(
            "header.{}.signature",
            base64url_no_pad(br#"{"sub":"u42","email":"e@x.test"}"#)
        );
        assert_eq!(uid_from_id_token(&token).as_deref(), Some("u42"));

        let token = format!(
            "header.{}.signature",
            base64url_no_pad(br#"{"user_id":"u7"}"#)
        );
        assert_eq!(uid_from_id_token(&token).as_deref(), Some("u7"));

        assert_eq!(uid_from_id_token("not-a-jwt"), None);
    }

    fn base64url_no_pad(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b = [
                chunk[0],
                chunk.get(1).copied().unwrap_or(0),
                chunk.get(2).copied().unwrap_or(0),
            ];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            out.push(TABLE[(n >> 18) as usize & 63] as char);
            out.push(TABLE[(n >> 12) as usize & 63] as char);
            if chunk.len() > 1 {
                out.push(TABLE[(n >> 6) as usize & 63] as char);
            }
            if chunk.len() > 2 {
                out.push(TABLE[n as usize & 63] as char);
            }
        }
        out
    }
}
