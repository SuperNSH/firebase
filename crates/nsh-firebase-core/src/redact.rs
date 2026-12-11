const HIDDEN: &str = "[redacted]";

pub fn redact(text: &str) -> String {
    hide_tokens(&hide_addresses_and_bearers(text))
}

fn hide_addresses_and_bearers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut after_bearer = false;
    while !rest.is_empty() {
        let end = rest.find(is_boundary).unwrap_or(rest.len());
        let (word, tail) = rest.split_at(end);
        if after_bearer && !word.is_empty() {
            out.push_str(HIDDEN);
        } else {
            out.push_str(&hide_address(word));
        }
        if !word.is_empty() {
            after_bearer = ends_with_bearer(word);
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

fn ends_with_bearer(word: &str) -> bool {
    let Some(start) = word.len().checked_sub("bearer".len()) else {
        return false;
    };
    let Some(last) = word.get(start..) else {
        return false;
    };
    last.eq_ignore_ascii_case("bearer") && !word[..start].ends_with(is_word)
}

fn hide_address(word: &str) -> String {
    if let Some(scheme) = word.find("://") {
        let (scheme, address) = word.split_at(scheme + 3);
        let path_end = address.find(['?', '#']).unwrap_or(address.len());
        let (address, query) = address.split_at(path_end);
        let host_end = address.find('/').unwrap_or(address.len());
        let host = address[..host_end].rfind('@').map_or(0, |at| at + 1);
        let hidden = if query.is_empty() { "" } else { "?[redacted]" };
        return format!("{scheme}{}{hidden}", &address[host..]);
    }
    word.to_owned()
}

fn hide_tokens(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut inside_word = false;
    while let Some(next) = rest.chars().next() {
        let token = if inside_word { 0 } else { token_len(rest) };
        let taken = token.max(next.len_utf8());
        out.push_str(if token > 0 { HIDDEN } else { &rest[..taken] });
        inside_word = rest[..taken].ends_with(is_word);
        rest = &rest[taken..];
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn run_len(text: &str) -> usize {
    text.find(|c| !is_word(c) && c != '-').unwrap_or(text.len())
}

fn token_len(text: &str) -> usize {
    if let Some(key) = text.strip_prefix("AIza") {
        let key = run_len(key);
        return if key >= 10 { "AIza".len() + key } else { 0 };
    }
    jwt_len(text).unwrap_or(0)
}

fn jwt_len(text: &str) -> Option<usize> {
    let header = run_len(text.strip_prefix("eyJ")?);
    let rest = text["eyJ".len() + header..].strip_prefix('.')?;
    let payload = run_len(rest);
    let signature = run_len(rest[payload..].strip_prefix('.')?);
    (header > 0 && payload > 0).then_some("eyJ..".len() + header + payload + signature)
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
