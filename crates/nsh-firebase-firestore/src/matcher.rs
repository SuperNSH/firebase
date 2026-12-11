use std::cmp::Ordering;

use serde_json::{Value as JsonValue, json};

use crate::{
    order::{compare_values, is_nan, is_null, list_of, type_order, values_equal},
    wire::Object,
};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LiveDoc {
    pub(crate) path: String,
    pub(crate) fields: Object,
    pub(crate) create_time: Option<String>,
    pub(crate) update_time: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LiveTarget {
    Document(String),
    Query {
        parent: String,
        query: JsonValue,
        limit_to_last: bool,
    },
}

#[derive(Debug, Clone)]
struct Order {
    field: String,
    descending: bool,
}

pub(crate) type DocComparator = Box<dyn Fn(&LiveDoc, &LiveDoc) -> Ordering>;

const DOCUMENT_ID: &str = "__name__";
const INEQUALITIES: [&str; 6] = [
    "LESS_THAN",
    "LESS_THAN_OR_EQUAL",
    "GREATER_THAN",
    "GREATER_THAN_OR_EQUAL",
    "NOT_EQUAL",
    "NOT_IN",
];

pub(crate) fn split_server_path(path: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut segment = String::new();
    let mut quoted = false;
    let mut chars = path.chars();
    while let Some(char) = chars.next() {
        match char {
            '\\' if quoted => segment.extend(chars.next()),
            '`' => quoted = !quoted,
            '.' if !quoted => segments.push(std::mem::take(&mut segment)),
            other => segment.push(other),
        }
    }
    segments.push(segment);
    segments
}

pub(crate) fn value_at<'a>(fields: &'a Object, segments: &[String]) -> Option<&'a JsonValue> {
    let (last, parents) = segments.split_last()?;
    let mut current = fields;
    for segment in parents {
        current = current
            .get(segment)?
            .get("mapValue")?
            .get("fields")?
            .as_object()?;
    }
    current.get(last).filter(|value| value.is_object())
}

fn field_of(doc: &LiveDoc, field: &str, database_name: &str) -> Option<JsonValue> {
    if field == DOCUMENT_ID {
        let name = format!("{database_name}/documents/{}", doc.path);
        return Some(json!({ "referenceValue": name }));
    }
    value_at(&doc.fields, &split_server_path(field)).cloned()
}

fn field_path_of(reference: &JsonValue) -> &str {
    reference["fieldPath"].as_str().unwrap_or_default()
}

fn inequality_fields(filter: &JsonValue, found: &mut Vec<String>) {
    for inner in filter["compositeFilter"]["filters"]
        .as_array()
        .into_iter()
        .flatten()
    {
        inequality_fields(inner, found);
    }
    let field_filter = &filter["fieldFilter"];
    if field_filter
        .get("op")
        .and_then(JsonValue::as_str)
        .is_some_and(|op| INEQUALITIES.contains(&op))
    {
        let field = field_path_of(&field_filter["field"]).to_owned();
        if field != DOCUMENT_ID && !found.contains(&field) {
            found.push(field);
        }
    }
}

fn explicit_orders(query: &JsonValue) -> Vec<Order> {
    query["orderBy"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|order| order.is_object())
        .map(|order| Order {
            field: field_path_of(&order["field"]).to_owned(),
            descending: order["direction"] == "DESCENDING",
        })
        .collect()
}

fn orders_of(query: &JsonValue) -> Vec<Order> {
    let mut orders = explicit_orders(query);
    let descending = orders.last().is_some_and(|order| order.descending);
    let mut unequal = Vec::new();
    inequality_fields(&query["where"], &mut unequal);
    unequal.sort();
    for field in unequal.into_iter().chain([DOCUMENT_ID.to_owned()]) {
        if !orders.iter().any(|order| order.field == field) {
            orders.push(Order { field, descending });
        }
    }
    orders
}

fn directed(compared: Ordering, descending: bool) -> Ordering {
    if descending {
        compared.reverse()
    } else {
        compared
    }
}

fn contains(list: &[&JsonValue], item: &JsonValue) -> bool {
    list.iter().any(|known| values_equal(known, item))
}

fn compare_by_orders(
    orders: &[Order],
    left: &LiveDoc,
    right: &LiveDoc,
    database_name: &str,
) -> Ordering {
    let null = json!({ "nullValue": null });
    for order in orders {
        let a = field_of(left, &order.field, database_name).unwrap_or_else(|| null.clone());
        let b = field_of(right, &order.field, database_name).unwrap_or_else(|| null.clone());
        let compared = compare_values(&a, &b);
        if compared.is_ne() {
            return directed(compared, order.descending);
        }
    }
    Ordering::Equal
}

fn compare_to_bound(
    orders: &[Order],
    values: &[JsonValue],
    doc: &LiveDoc,
    database_name: &str,
) -> Ordering {
    for (order, value) in orders.iter().zip(values) {
        let Some(own) = field_of(doc, &order.field, database_name) else {
            continue;
        };
        if !value.is_object() {
            continue;
        }
        let compared = compare_values(&own, value);
        if compared.is_ne() {
            return directed(compared, order.descending);
        }
    }
    Ordering::Equal
}

fn field_filter_matches(filter: &JsonValue, doc: &LiveDoc, database_name: &str) -> bool {
    let Some(own) = field_of(doc, field_path_of(&filter["field"]), database_name) else {
        return false;
    };
    let null = json!({ "nullValue": null });
    let value = Some(&filter["value"])
        .filter(|value| value.is_object())
        .unwrap_or(&null);
    let values = list_of(Some(value)).unwrap_or_default();
    let own_list = list_of(Some(&own)).unwrap_or_default();
    let comparable = type_order(&own) == type_order(value);
    let compared = compare_values(&own, value);
    match filter["op"].as_str().unwrap_or_default() {
        "EQUAL" => comparable && compared.is_eq(),
        "NOT_EQUAL" => !is_null(Some(&own)) && compared.is_ne(),
        "LESS_THAN" => comparable && compared.is_lt(),
        "LESS_THAN_OR_EQUAL" => comparable && compared.is_le(),
        "GREATER_THAN" => comparable && compared.is_gt(),
        "GREATER_THAN_OR_EQUAL" => comparable && compared.is_ge(),
        "ARRAY_CONTAINS" => contains(&own_list, value),
        "ARRAY_CONTAINS_ANY" => own_list.iter().any(|item| contains(&values, item)),
        "IN" => contains(&values, &own),
        "NOT_IN" => !contains(&values, &null) && !is_null(Some(&own)) && !contains(&values, &own),
        _ => false,
    }
}

fn unary_filter_matches(filter: &JsonValue, doc: &LiveDoc, database_name: &str) -> bool {
    let own = field_of(doc, field_path_of(&filter["field"]), database_name);
    let own = own.as_ref();
    match filter["op"].as_str().unwrap_or_default() {
        "IS_NULL" => is_null(own),
        "IS_NAN" => is_nan(own),
        "IS_NOT_NULL" => own.is_some() && !is_null(own),
        "IS_NOT_NAN" => own.is_some() && !is_null(own) && !is_nan(own),
        _ => false,
    }
}

fn filter_matches(filter: &JsonValue, doc: &LiveDoc, database_name: &str) -> bool {
    if !filter.is_object() {
        return true;
    }
    let composite = &filter["compositeFilter"];
    if composite.is_object() {
        let mut inner = composite["filters"].as_array().into_iter().flatten();
        let each = |item: &JsonValue| filter_matches(item, doc, database_name);
        if composite["op"] == "OR" {
            return inner.any(each);
        }
        return inner.all(each);
    }
    if filter["fieldFilter"].is_object() {
        return field_filter_matches(&filter["fieldFilter"], doc, database_name);
    }
    if filter["unaryFilter"].is_object() {
        return unary_filter_matches(&filter["unaryFilter"], doc, database_name);
    }
    true
}

fn in_scope(parent: &str, query: &JsonValue, path: &str) -> bool {
    let from = &query["from"][0];
    let parent: Vec<&str> = parent
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let segments: Vec<&str> = path.split('/').collect();
    if segments.len() < 2 || !segments.starts_with(&parent) {
        return false;
    }
    if from["collectionId"].as_str() != Some(segments[segments.len() - 2]) {
        return false;
    }
    if from["allDescendants"] == true {
        return segments.len() > parent.len() && (segments.len() - parent.len()).is_multiple_of(2);
    }
    segments.len() == parent.len() + 2
}

pub(crate) fn matches(target: &LiveTarget, doc: &LiveDoc, database_name: &str) -> bool {
    let LiveTarget::Query { parent, query, .. } = target else {
        return matches!(target, LiveTarget::Document(path) if *path == doc.path);
    };
    if !in_scope(parent, query, &doc.path) || !filter_matches(&query["where"], doc, database_name) {
        return false;
    }
    for order in explicit_orders(query) {
        if field_of(doc, &order.field, database_name).is_none() {
            return false;
        }
    }
    let orders = orders_of(query);
    let start = &query["startAt"];
    if let Some(values) = start["values"].as_array() {
        let compared = compare_to_bound(&orders, values, doc, database_name);
        let inclusive = start["before"] == true;
        if compared.is_lt() || (!inclusive && compared.is_eq()) {
            return false;
        }
    }
    let end = &query["endAt"];
    if let Some(values) = end["values"].as_array() {
        let compared = compare_to_bound(&orders, values, doc, database_name);
        let exclusive = end["before"] == true;
        if compared.is_gt() || (exclusive && compared.is_eq()) {
            return false;
        }
    }
    true
}

pub(crate) fn comparator(target: &LiveTarget, database_name: &str) -> DocComparator {
    let LiveTarget::Query {
        query,
        limit_to_last,
        ..
    } = target
    else {
        return Box::new(|left, right| left.path.cmp(&right.path));
    };
    let orders = orders_of(query);
    let database_name = database_name.to_owned();
    let flip = *limit_to_last;
    Box::new(move |left, right| {
        directed(
            compare_by_orders(&orders, left, right, &database_name),
            flip,
        )
    })
}

pub(crate) fn limit_of(target: &LiveTarget) -> Option<(usize, bool)> {
    let LiveTarget::Query {
        query,
        limit_to_last,
        ..
    } = target
    else {
        return None;
    };
    let limit = query["limit"]
        .as_u64()
        .or_else(|| query["limit"]["value"].as_u64())?;
    Some((usize::try_from(limit).ok()?, *limit_to_last))
}
