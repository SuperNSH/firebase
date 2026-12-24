use nsh_core::element::codes;

pub(crate) const UNAVAILABLE: &str = codes::UNAVAILABLE;

pub(crate) const MAX_SCHEME_LEN: usize = 255;

const REFUSED_SCHEMES: &[&str] = &[
    "http",
    "https",
    "file",
    "javascript",
    "vbscript",
    "data",
    "blob",
    "about",
    "asset",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AuthSessionRequest {
    pub(crate) url: String,
    pub(crate) callback_scheme: String,
    pub(crate) ephemeral: bool,
}

impl AuthSessionRequest {
    pub(crate) fn new(url: impl Into<String>, callback_scheme: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            callback_scheme: callback_scheme.into(),
            ephemeral: false,
        }
    }

    pub(crate) fn ephemeral(mut self, ephemeral: bool) -> Self {
        self.ephemeral = ephemeral;
        self
    }

    pub(crate) fn check(&self) -> Result<(), AuthSessionError> {
        let failed = |message: String| Err(AuthSessionError::failed(message));
        let parsed = match url::Url::parse(&self.url) {
            Ok(parsed) if !self.url.chars().any(char::is_whitespace) => parsed,
            Ok(_) => return failed("openAuthSession: the URL has spaces".into()),
            Err(e) => return failed(format!("openAuthSession: not a URL: {e}")),
        };
        if !matches!(parsed.scheme(), "https" | "http") {
            return failed(format!(
                "openAuthSession: the sign-in page is a web address, not a `{}:` URL",
                parsed.scheme()
            ));
        }
        let scheme = &self.callback_scheme;
        if scheme.len() > MAX_SCHEME_LEN {
            return failed(format!(
                "openAuthSession: a callback scheme has at most {MAX_SCHEME_LEN} bytes (this one has {})",
                scheme.len()
            ));
        }
        let mut chars = scheme.chars();
        let valid = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if !valid {
            return failed(format!(
                "openAuthSession: `{scheme}` is not a URL scheme (give it without `:`)"
            ));
        }
        if REFUSED_SCHEMES.contains(&scheme.to_ascii_lowercase().as_str()) {
            return failed(format!(
                "openAuthSession: `{scheme}:` is not a callback scheme (use one of the app's own)"
            ));
        }
        Ok(())
    }

    pub(crate) fn scheme(&self) -> String {
        self.callback_scheme.to_ascii_lowercase()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AuthSessionOutcome {
    Completed(String),
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AuthSessionError {
    pub(crate) code: Option<String>,
    pub(crate) message: String,
}

impl AuthSessionError {
    pub(crate) fn failed(message: impl Into<String>) -> Self {
        Self {
            code: None,
            message: message.into(),
        }
    }

    #[cfg(any(target_os = "android", test))]
    pub(crate) fn unavailable(message: impl Into<String>) -> Self {
        Self {
            code: Some(UNAVAILABLE.into()),
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_opens_a_web_page_and_ends_with_an_app_scheme() {
        let ok = AuthSessionRequest::new("https://example.com/authorize?x=1", "com.example.app");
        assert!(ok.check().is_ok());
        assert!(
            AuthSessionRequest::new("http://127.0.0.1:8080/authorize", "my-app+1")
                .check()
                .is_ok()
        );
        for (url, scheme) in [
            ("myapp://authorize", "myapp"),
            ("javascript:alert(1)", "myapp"),
            ("https://example.com/a b", "myapp"),
            ("https://example.com", ""),
            ("https://example.com", "myapp:"),
            ("https://example.com", "1app"),
            ("https://example.com", "https"),
            ("https://example.com", "HTTP"),
            ("https://example.com", "file"),
        ] {
            assert!(
                AuthSessionRequest::new(url, scheme).check().is_err(),
                "{url} {scheme}"
            );
        }
        let google = "com.googleusercontent.apps.123456789012-a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6";
        assert!(
            AuthSessionRequest::new("https://example.com", google)
                .check()
                .is_ok()
        );
        let long = "a".repeat(MAX_SCHEME_LEN + 1);
        assert!(
            AuthSessionRequest::new("https://example.com", long)
                .check()
                .is_err()
        );
    }

    #[test]
    fn the_callback_scheme_is_lowered() {
        let request = AuthSessionRequest::new("https://example.com", "MyApp");
        assert_eq!(request.scheme(), "myapp");
    }

    #[test]
    fn errors_keep_their_codes() {
        let error = AuthSessionError::unavailable("no browser");
        assert_eq!(error.code.as_deref(), Some(UNAVAILABLE));
        assert_eq!(error.message, "no browser");
        assert_eq!(AuthSessionError::failed("x").code, None);
    }
}
