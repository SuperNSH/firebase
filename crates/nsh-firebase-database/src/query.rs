use std::collections::BTreeMap;

use serde_json::{Map, Value as JsonValue, json};

use nsh_firebase_core::error::{FirebaseError, INVALID_ARGUMENT};

use crate::node::{
    MAX_NAME, MIN_NAME, Node, PRIORITY, compare_names, compare_nodes, join_path, parse_path,
};

pub const ORDER_KEY: &str = "$key";
pub const ORDER_VALUE: &str = "$value";
pub const ORDER_PRIORITY: &str = "$priority";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    Child(String),
    Key,
    Value,
    Priority,
}

impl Order {
    pub fn as_param(&self) -> String {
        match self {
            Order::Child(key) => key.clone(),
            Order::Key => ORDER_KEY.to_owned(),
            Order::Value => ORDER_VALUE.to_owned(),
            Order::Priority => ORDER_PRIORITY.to_owned(),
        }
    }

    pub fn parse(order_by: &str) -> Order {
        match order_by {
            ORDER_KEY => Order::Key,
            ORDER_VALUE => Order::Value,
            ORDER_PRIORITY => Order::Priority,
            key => Order::Child(key.to_owned()),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueryParams {
    pub order_by: Option<String>,
    pub start_at: Option<JsonValue>,
    pub start_after: Option<JsonValue>,
    pub start_key: Option<String>,
    pub end_at: Option<JsonValue>,
    pub end_before: Option<JsonValue>,
    pub end_key: Option<String>,
    pub equal_to: Option<JsonValue>,
    pub limit_to_first: Option<u32>,
    pub limit_to_last: Option<u32>,
}

struct Bound {
    value: JsonValue,
    key: Option<String>,
    inclusive: bool,
}

type Entry = (String, Node);

fn invalid(message: &str) -> FirebaseError {
    FirebaseError::new(INVALID_ARGUMENT, message)
}

fn count<T>(values: &[&Option<T>]) -> usize {
    values.iter().filter(|value| value.is_some()).count()
}

impl QueryParams {
    pub fn validate(&self) -> Result<(), FirebaseError> {
        if self.limit_to_first.is_some() && self.limit_to_last.is_some() {
            return Err(invalid("limitToFirst and limitToLast cannot combine"));
        }
        if self.limit_to_first == Some(0) || self.limit_to_last == Some(0) {
            return Err(invalid("a limit is a positive integer"));
        }
        if count(&[&self.start_at, &self.start_after, &self.equal_to]) > 1 {
            return Err(invalid("a query has one start"));
        }
        if count(&[&self.end_at, &self.end_before, &self.equal_to]) > 1 {
            return Err(invalid("a query has one end"));
        }
        let by_key = self.order() == Order::Key;
        let bounds = [
            &self.start_at,
            &self.start_after,
            &self.end_at,
            &self.end_before,
            &self.equal_to,
        ];
        for bound in bounds.into_iter().flatten() {
            if by_key && !bound.is_string() {
                return Err(invalid("a query ordered by key is bound by a string"));
            }
            if bound.is_array() || bound.is_object() {
                return Err(invalid(
                    "a query is bound by a string, number, boolean or null",
                ));
            }
        }
        if by_key && count(&[&self.start_key, &self.end_key]) > 0 {
            return Err(invalid("a query ordered by key takes no second key"));
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<Vec<(String, String)>, FirebaseError> {
        self.validate()?;
        if self.is_empty() {
            return Ok(Vec::new());
        }
        let order_by = self.order().as_param();
        let mut params = vec![(
            "orderBy".to_owned(),
            encode_component(&JsonValue::String(order_by).to_string()),
        )];
        for (name, value, key) in [
            ("startAt", &self.start_at, &self.start_key),
            ("startAfter", &self.start_after, &self.start_key),
            ("endAt", &self.end_at, &self.end_key),
            ("endBefore", &self.end_before, &self.end_key),
            ("equalTo", &self.equal_to, &self.start_key),
        ] {
            let Some(value) = value else { continue };
            let bound = match key {
                Some(key) => format!("{value},{}", JsonValue::String(key.clone())),
                None => value.to_string(),
            };
            params.push((name.to_owned(), encode_component(&bound)));
        }
        if let Some(limit) = self.limit_to_first {
            params.push(("limitToFirst".to_owned(), limit.to_string()));
        }
        if let Some(limit) = self.limit_to_last {
            params.push(("limitToLast".to_owned(), limit.to_string()));
        }
        Ok(params)
    }

    pub fn is_empty(&self) -> bool {
        *self == QueryParams::default()
    }

    pub(crate) fn order(&self) -> Order {
        Order::parse(self.order_by.as_deref().unwrap_or(ORDER_PRIORITY))
    }

    pub(crate) fn loads_everything(&self) -> bool {
        let ordered = QueryParams {
            order_by: self.order_by.clone(),
            ..QueryParams::default()
        };
        *self == ordered
    }

    fn start(&self) -> Option<Bound> {
        let inclusive = self.start_after.is_none();
        let value = self
            .equal_to
            .as_ref()
            .or(self.start_at.as_ref())
            .or(self.start_after.as_ref())?;
        let past_every_key = !inclusive && self.order() != Order::Key;
        Some(Bound {
            value: value.clone(),
            key: self
                .start_key
                .clone()
                .or_else(|| past_every_key.then(|| MAX_NAME.to_owned())),
            inclusive,
        })
    }

    fn end(&self) -> Option<Bound> {
        let inclusive = self.end_before.is_none();
        let value = self
            .equal_to
            .as_ref()
            .or(self.end_at.as_ref())
            .or(self.end_before.as_ref())?;
        let before_every_key = !inclusive && self.order() != Order::Key;
        Some(Bound {
            value: value.clone(),
            key: self
                .end_key
                .clone()
                .or_else(|| before_every_key.then(|| MIN_NAME.to_owned())),
            inclusive,
        })
    }

    pub(crate) fn wire(&self) -> JsonValue {
        let mut wire = Map::new();
        let bounds = [
            (self.start(), ["sp", "sn", "sin"]),
            (self.end(), ["ep", "en", "ein"]),
        ];
        for (bound, [value, key, inclusive]) in bounds {
            let Some(bound) = bound else { continue };
            wire.insert(value.to_owned(), bound.value);
            if let Some(name) = bound.key {
                wire.insert(key.to_owned(), name.into());
            }
            wire.insert(inclusive.to_owned(), bound.inclusive.into());
        }
        if let Some(limit) = self.limit_to_first.or(self.limit_to_last) {
            let side = if self.limit_to_first.is_some() {
                "l"
            } else {
                "r"
            };
            wire.insert("l".to_owned(), limit.into());
            wire.insert("vf".to_owned(), side.into());
        }
        let index = match self.order() {
            Order::Key => Some(".key".to_owned()),
            Order::Value => Some(".value".to_owned()),
            Order::Child(path) => Some(join_path(&parse_path(&path))[1..].to_owned()),
            Order::Priority => None,
        };
        if let Some(index) = index {
            wire.insert("i".to_owned(), index.into());
        }
        JsonValue::Object(wire)
    }

    pub(crate) fn id(&self) -> String {
        wire_id(&self.wire())
    }

    pub(crate) fn compare(&self, a: &Entry, b: &Entry) -> std::cmp::Ordering {
        let order = self.order();
        if order == Order::Key {
            return compare_names(&a.0, &b.0);
        }
        compare_nodes(&sort_node(&order, &a.1), &sort_node(&order, &b.1))
            .then_with(|| compare_names(&a.0, &b.0))
    }

    pub(crate) fn moves(&self, before: &Node, after: &Node) -> bool {
        let order = self.order();
        order != Order::Key
            && compare_nodes(&sort_node(&order, before), &sort_node(&order, after)).is_ne()
    }

    pub(crate) fn sorted(&self, node: &Node) -> Vec<Entry> {
        let mut entries: Vec<Entry> = node
            .children()
            .iter()
            .map(|(key, child)| (key.clone(), child.clone()))
            .collect();
        entries.sort_by(|a, b| self.compare(a, b));
        entries
    }

    fn compare_to(&self, entry: &Entry, bound: &Bound, open_key: &str) -> std::cmp::Ordering {
        let order = self.order();
        if order == Order::Key {
            return compare_names(&entry.0, bound.value.as_str().unwrap_or_default());
        }
        compare_nodes(&sort_node(&order, &entry.1), &Node::from_json(&bound.value))
            .then_with(|| compare_names(&entry.0, bound.key.as_deref().unwrap_or(open_key)))
    }

    pub(crate) fn select(&self, node: &Node) -> Node {
        if self.loads_everything() {
            return node.clone();
        }
        let (start, end) = (self.start(), self.end());
        let mut entries = self.sorted(node);
        entries.retain(|entry| {
            let after_start = start.as_ref().is_none_or(|start| {
                let side = self.compare_to(entry, start, MIN_NAME);
                side.is_gt() || (side.is_eq() && start.inclusive)
            });
            let before_end = end.as_ref().is_none_or(|end| {
                let side = self.compare_to(entry, end, MAX_NAME);
                side.is_lt() || (side.is_eq() && end.inclusive)
            });
            after_start && before_end
        });
        if let Some(limit) = self.limit_to_first {
            entries.truncate(limit as usize);
        }
        if let Some(limit) = self.limit_to_last {
            entries.drain(..entries.len().saturating_sub(limit as usize));
        }
        if entries.is_empty() {
            return Node::empty();
        }
        if entries.len() == node.children().len() {
            return node.clone();
        }
        Node::of_children(entries.into_iter().collect())
    }
}

pub(crate) fn wire_id(wire: &JsonValue) -> String {
    let sorted: BTreeMap<&String, &JsonValue> = wire.as_object().into_iter().flatten().collect();
    if sorted.is_empty() {
        return "default".to_owned();
    }
    json!(sorted).to_string()
}

fn sort_node(order: &Order, node: &Node) -> Node {
    match order {
        Order::Child(path) => node.at(&parse_path(path)),
        Order::Priority => node.child(PRIORITY),
        Order::Key | Order::Value => node.clone(),
    }
}

pub fn sort_children(root: &mut JsonValue, order: &Order) {
    let JsonValue::Object(entries) = root else {
        return;
    };
    let mut sorted: Vec<(String, JsonValue)> = entries
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let key_order = matches!(order, Order::Key | Order::Priority);
    sorted.sort_by(|a, b| {
        if key_order {
            compare_names(&a.0, &b.0)
        } else {
            let a_value = child_value(&a.1, order);
            let b_value = child_value(&b.1, order);
            compare_values(&a_value, &b_value).then_with(|| compare_names(&a.0, &b.0))
        }
    });
    *entries = sorted.into_iter().collect();
}

fn child_value(value: &JsonValue, order: &Order) -> JsonValue {
    match order {
        Order::Child(key) => {
            let mut at = value;
            for part in key.split('/') {
                at = at.get(part).unwrap_or(&JsonValue::Null);
            }
            at.clone()
        }
        Order::Value => value.clone(),
        Order::Key | Order::Priority => JsonValue::Null,
    }
}

pub fn compare_values(a: &JsonValue, b: &JsonValue) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let rank = |value: &JsonValue| match value {
        JsonValue::Null => 0,
        JsonValue::Bool(false) => 1,
        JsonValue::Bool(true) => 2,
        JsonValue::Number(_) => 3,
        JsonValue::String(_) => 4,
        JsonValue::Array(_) | JsonValue::Object(_) => 5,
    };
    match rank(a).cmp(&rank(b)) {
        Ordering::Equal => match (a, b) {
            (JsonValue::Number(a), JsonValue::Number(b)) => a
                .as_f64()
                .partial_cmp(&b.as_f64())
                .unwrap_or(Ordering::Equal),
            (JsonValue::String(a), JsonValue::String(b)) => a.cmp(b),
            _ => Ordering::Equal,
        },
        order => order,
    }
}

pub fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_query_encodes_in_a_fixed_order() {
        let query = QueryParams {
            order_by: Some("height".to_owned()),
            start_at: Some(json!(3)),
            end_at: Some(json!("pterodactyl")),
            limit_to_first: Some(2),
            ..QueryParams::default()
        };
        let encoded = query.encode().unwrap();
        let pairs: Vec<String> = encoded.iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(
            pairs.join("&"),
            "orderBy=%22height%22&startAt=3&endAt=%22pterodactyl%22&limitToFirst=2"
        );
    }

    #[test]
    fn key_and_value_orders_encode_as_the_docs_write_them() {
        let by_key = QueryParams {
            order_by: Some(ORDER_KEY.to_owned()),
            start_at: Some(json!("a")),
            ..QueryParams::default()
        };
        assert_eq!(
            by_key.encode().unwrap(),
            vec![
                ("orderBy".to_owned(), encode_component(r#""$key""#)),
                ("startAt".to_owned(), "%22a%22".to_owned())
            ]
        );
    }

    #[test]
    fn a_filter_without_orderby_orders_by_priority() {
        let query = QueryParams {
            limit_to_first: Some(2),
            ..QueryParams::default()
        };
        assert_eq!(
            query.encode().unwrap(),
            vec![
                ("orderBy".to_owned(), encode_component(r#""$priority""#)),
                ("limitToFirst".to_owned(), "2".to_owned())
            ]
        );
    }

    #[test]
    fn two_limits_are_invalid_argument() {
        let query = QueryParams {
            order_by: Some(ORDER_KEY.to_owned()),
            limit_to_first: Some(2),
            limit_to_last: Some(2),
            ..QueryParams::default()
        };
        assert_eq!(query.encode().unwrap_err().code, INVALID_ARGUMENT);
    }

    #[test]
    fn an_empty_query_encodes_nothing() {
        let query = QueryParams::default();
        assert_eq!(query.encode().unwrap(), Vec::<(String, String)>::new());
        assert!(query.is_empty());
    }

    #[test]
    fn children_sort_null_false_true_number_string_object() {
        let value = json!({
            "an_object": {"deep": true},
            "a_string": "zeta",
            "a_number": 42,
            "true_value": true,
            "a_null": null,
            "a_false": false,
        });
        let mut sorted = value;
        sort_children(&mut sorted, &Order::Value);
        let order: Vec<&str> = sorted
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            order,
            [
                "a_null",
                "a_false",
                "true_value",
                "a_number",
                "a_string",
                "an_object"
            ]
        );
    }

    #[test]
    fn integer_keys_sort_first_and_numerically() {
        let mut keys = json!({
            "zeta": 1,
            "20": 1,
            "alpha": 1,
            "3": 1,
        });
        sort_children(&mut keys, &Order::Key);
        let order: Vec<&str> = keys
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(order, ["3", "20", "alpha", "zeta"]);
    }

    #[test]
    fn a_child_order_reads_a_nested_path_and_sorts_numbers() {
        let value = json!({
            "b": {"meta": {"score": 9}},
            "a": {"meta": {"score": 1}},
            "c": {},
        });
        let mut sorted = value;
        sort_children(&mut sorted, &Order::Child("meta/score".to_owned()));
        let order: Vec<&str> = sorted
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(order, ["c", "a", "b"]);
    }

    #[test]
    fn encoding_matches_javascripts_encodeuricomponent_on_shared_characters() {
        assert_eq!(encode_component(r#""$key""#), "%22%24key%22");
        assert_eq!(encode_component("a b&c"), "a%20b%26c");
        assert_eq!(
            encode_component("safe-_育苗.~"),
            "safe-_%E8%82%B2%E8%8B%97.~"
        );
    }

    #[test]
    fn order_parses_the_dollar_forms() {
        assert_eq!(Order::parse("$key"), Order::Key);
        assert_eq!(Order::parse("$value"), Order::Value);
        assert_eq!(
            Order::parse("meta/score"),
            Order::Child("meta/score".to_owned())
        );
        assert_eq!(Order::Child("meta".to_owned()).as_param(), "meta");
        assert_eq!(Order::Key.as_param(), "$key");
    }
}
