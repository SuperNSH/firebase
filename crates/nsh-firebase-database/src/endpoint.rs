use crate::query::encode_component;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Endpoint {
    pub base: String,
    pub secure: bool,
    pub host: String,
    pub namespace: Option<String>,
}

impl Endpoint {
    pub(crate) fn parse(url: &str) -> Self {
        let (address, query) = url.split_once('?').unwrap_or((url, ""));
        let base = address.trim_end_matches('/').to_owned();
        let host = base
            .split_once("://")
            .map_or(base.as_str(), |(_, host)| host)
            .split('/')
            .next()
            .unwrap_or_default()
            .to_owned();
        let named = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("ns="))
            .and_then(decode_component);
        Self {
            secure: !base.starts_with("http://"),
            namespace: named.or_else(|| firebase_namespace(&host).map(str::to_owned)),
            base,
            host,
        }
    }

    fn namespace_param(&self, host: &str) -> Option<String> {
        let namespace = self.namespace.as_ref()?;
        let own = format!("{namespace}.").to_lowercase();
        (!host.to_lowercase().starts_with(&own))
            .then(|| format!("ns={}", encode_component(namespace)))
    }

    pub(crate) fn socket_url(&self, host: &str) -> String {
        let scheme = if self.secure { "wss" } else { "ws" };
        let namespace = self
            .namespace_param(host)
            .map_or_else(String::new, |param| format!("&{param}"));
        format!("{scheme}://{host}/.ws?v=5{namespace}")
    }

    pub(crate) fn long_poll_url(&self, host: &str) -> String {
        let scheme = if self.secure { "https" } else { "http" };
        let namespace = self
            .namespace_param(host)
            .map_or_else(String::new, |param| format!("&{param}"));
        format!("{scheme}://{host}/.lp?v=5{namespace}")
    }

    pub(crate) fn rest_url(&self, path: &[String], params: &[(String, String)]) -> String {
        let path = path
            .iter()
            .map(|part| encode_component(part))
            .collect::<Vec<_>>()
            .join("/");
        let mut pairs: Vec<String> = params
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        pairs.extend(self.namespace_param(&self.host));
        let query = if pairs.is_empty() {
            String::new()
        } else {
            format!("?{}", pairs.join("&"))
        };
        format!("{}/{path}.json{query}", self.base)
    }
}

pub(crate) fn decode_component(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        rest = tail;
        if first != b'%' {
            bytes.push(first);
            continue;
        }
        let (digits, tail) = rest.split_at_checked(2)?;
        bytes.push(u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?);
        rest = tail;
    }
    String::from_utf8(bytes).ok()
}

pub(crate) fn firebase_namespace(host: &str) -> Option<&str> {
    let lower = host.to_lowercase();
    let known = [".firebaseio.com", ".firebasedatabase.app"];
    known
        .iter()
        .any(|domain| lower.ends_with(domain))
        .then(|| host.split('.').next())
        .flatten()
        .filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_firebase_address_names_its_namespace() {
        let endpoint = Endpoint::parse("https://demo-nsh-default-rtdb.firebaseio.com/");
        assert_eq!(endpoint.namespace.as_deref(), Some("demo-nsh-default-rtdb"));
        assert_eq!(
            endpoint.socket_url(&endpoint.host),
            "wss://demo-nsh-default-rtdb.firebaseio.com/.ws?v=5"
        );
        assert_eq!(
            endpoint.socket_url("s-usc1.firebaseio.com"),
            "wss://s-usc1.firebaseio.com/.ws?v=5&ns=demo-nsh-default-rtdb"
        );
    }

    #[test]
    fn an_emulator_address_carries_the_namespace_it_is_given() {
        let endpoint = Endpoint::parse("http://127.0.0.1:19000?ns=demo-nsh");
        assert_eq!(
            endpoint.socket_url(&endpoint.host),
            "ws://127.0.0.1:19000/.ws?v=5&ns=demo-nsh"
        );
        assert_eq!(
            endpoint.long_poll_url(&endpoint.host),
            "http://127.0.0.1:19000/.lp?v=5&ns=demo-nsh"
        );
        let path = ["a b".to_owned(), "c".to_owned()];
        let params = [("orderBy".to_owned(), "x".to_owned())];
        assert_eq!(
            endpoint.rest_url(&path, &params),
            "http://127.0.0.1:19000/a%20b/c.json?orderBy=x&ns=demo-nsh"
        );
    }

    #[test]
    fn a_component_decodes_or_is_refused() {
        assert_eq!(
            decode_component("a%20b/%C3%A9").as_deref(),
            Some("a b/\u{e9}")
        );
        assert_eq!(decode_component("a%2"), None);
        assert_eq!(decode_component("%ff"), None);
    }

    #[test]
    fn a_plain_address_has_no_namespace() {
        let endpoint = Endpoint::parse("http://127.0.0.1:19000");
        assert_eq!(endpoint.namespace, None);
        assert_eq!(endpoint.rest_url(&[], &[]), "http://127.0.0.1:19000/.json");
        assert_eq!(firebase_namespace("evil.test"), None);
    }
}
