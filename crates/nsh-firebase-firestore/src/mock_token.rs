use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use nsh_firebase_core::FirebaseError;
use serde_json::{Value as JsonValue, json};

use crate::wire::invalid_argument;

#[derive(Clone)]
pub enum MockUserToken {
    Token(String),
    Claims(JsonValue),
}

impl MockUserToken {
    pub(crate) fn token(self, project_id: &str) -> Result<String, FirebaseError> {
        let claims = match self {
            Self::Token(token) => return Ok(token),
            Self::Claims(claims) => claims,
        };
        let user = claims["sub"]
            .as_str()
            .or(claims["user_id"].as_str())
            .filter(|user| !user.is_empty())
            .ok_or_else(|| invalid_argument("mockUserToken needs a sub or a user_id"))?;
        if claims.get("uid").is_some() {
            return Err(invalid_argument("mockUserToken takes sub in place of uid"));
        }
        let now = claims["iat"].as_i64().unwrap_or_default();
        let mut payload = json!({
            "iss": format!("https://securetoken.google.com/{project_id}"),
            "aud": project_id,
            "iat": now,
            "exp": now.saturating_add(3600),
            "auth_time": now,
            "sub": user,
            "user_id": user,
            "firebase": { "sign_in_provider": "custom", "identities": {} },
        });
        if let (Some(payload), Some(claims)) = (payload.as_object_mut(), claims.as_object()) {
            payload.extend(claims.clone());
        }
        let header = json!({ "alg": "none", "type": "JWT" });
        let encode = |value: &JsonValue| URL_SAFE_NO_PAD.encode(value.to_string());
        Ok(format!("{}.{}.", encode(&header), encode(&payload)))
    }
}
