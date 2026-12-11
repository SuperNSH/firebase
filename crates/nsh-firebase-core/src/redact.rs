const HIDDEN: &str = "[redacted]";

pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut after_bearer = false;
    while !rest.is_empty() {
        let end = rest.find(is_boundary).unwrap_or(rest.len());
        let (word, tail) = rest.split_at(end);
        if after_bearer && !word.is_empty() {
            out.push_str(HIDDEN);
        } else {
            out.push_str(&redact_word(word));
        }
        if !word.is_empty() {
            after_bearer = word.eq_ignore_ascii_case("bearer");
        }
        let gap = tail.find(|c| !is_boundary(c)).unwrap_or(tail.len());
        out.push_str(&tail[..gap]);
        rest = &tail[gap..];
    }
    out
}

fn is_boundary(c: char) -> bool {
    c.is_whitespace() || matches!(c, '`' | '"' | '\'')
}

fn redact_word(word: &str) -> String {
    if let Some(scheme) = word.find("://") {
        let (scheme, address) = word.split_at(scheme + 3);
        let path_end = address.find(['?', '#']).unwrap_or(address.len());
        let (address, query) = address.split_at(path_end);
        let host_end = address.find('/').unwrap_or(address.len());
        let host = address[..host_end].rfind('@').map_or(0, |at| at + 1);
        let hidden = if query.is_empty() { "" } else { "?[redacted]" };
        return format!("{scheme}{}{hidden}", &address[host..]);
    }
    let token = word.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    let is_jwt = token.starts_with("eyJ") && token.matches('.').count() >= 2;
    let is_api_key = token.starts_with("AIza") && token.len() > 14;
    if is_jwt || is_api_key {
        return HIDDEN.to_owned();
    }
    word.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_string_and_user_info_never_survive() {
        assert_eq!(
            redact("fetch POST https://a.test/v1/x?key=demo-key is not granted"),
            "fetch POST https://a.test/v1/x?[redacted] is not granted"
        );
        assert_eq!(redact("wss://ada:pw@a.test/ws"), "wss://a.test/ws");
    }

    #[test]
    fn tokens_and_keys_never_survive() {
        let key = format!("AIza{}", "0".repeat(35));
        assert_eq!(redact(&format!("key {key}")), "key [redacted]");
        assert_eq!(redact("got eyJhbGci.eyJzdWIi.sig"), "got [redacted]");
        assert_eq!(
            redact("Authorization: Bearer abc.def"),
            "Authorization: Bearer [redacted]"
        );
    }

    #[test]
    fn a_secret_inside_a_longer_word_never_survives() {
        let key = format!("AIza{}", "0".repeat(35));
        assert_eq!(
            redact(&format!("POST /v1/accounts:signUp?key={key} failed")),
            "POST /v1/accounts:signUp?key=[redacted] failed"
        );
        assert_eq!(
            redact("idToken=eyJhbGci.eyJzdWIi.sig&x=1"),
            "idToken=[redacted]&x=1"
        );
        assert_eq!(redact("(Bearer abc.def"), "(Bearer [redacted]");
        assert_eq!(
            redact(&format!("https://a.test/{key}")),
            "https://a.test/[redacted]"
        );
    }

    #[test]
    fn ordinary_text_is_unchanged() {
        let text = "`firebase.core.ping` is not granted: add `a.test`  to nsh.json";
        assert_eq!(redact(text), text);
    }
}
