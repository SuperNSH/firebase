use std::cmp::Ordering;

use serde_json::Value as JsonValue;

use crate::value::{Bytes, Timestamp};

const NULL_ORDER: u8 = 0;
const NUMBER_ORDER: u8 = 2;
const VECTOR: &str = "__vector__";

fn has(value: &JsonValue, key: &str) -> bool {
    value
        .as_object()
        .is_some_and(|object| object.contains_key(key))
}

fn array_values(value: &JsonValue) -> Vec<&JsonValue> {
    value["arrayValue"]["values"]
        .as_array()
        .map(|values| values.iter().filter(|item| item.is_object()).collect())
        .unwrap_or_default()
}

fn is_vector(value: &JsonValue) -> bool {
    value["mapValue"].is_object()
        && value["mapValue"]["fields"]["__type__"]["stringValue"] == VECTOR
}

fn vector_values(value: &JsonValue) -> Vec<&JsonValue> {
    array_values(&value["mapValue"]["fields"]["value"])
}

pub(crate) fn type_order(value: &JsonValue) -> u8 {
    if has(value, "nullValue") {
        NULL_ORDER
    } else if has(value, "booleanValue") {
        1
    } else if has(value, "integerValue") || has(value, "doubleValue") {
        NUMBER_ORDER
    } else if has(value, "timestampValue") {
        3
    } else if has(value, "stringValue") {
        5
    } else if has(value, "bytesValue") {
        6
    } else if has(value, "referenceValue") {
        7
    } else if has(value, "geoPointValue") {
        8
    } else if has(value, "arrayValue") {
        9
    } else if is_vector(value) {
        10
    } else {
        11
    }
}

pub(crate) fn is_null(value: Option<&JsonValue>) -> bool {
    value.is_some_and(|value| type_order(value) == NULL_ORDER)
}

pub(crate) fn is_number(value: Option<&JsonValue>) -> bool {
    value.is_some_and(|value| type_order(value) == NUMBER_ORDER)
}

pub(crate) fn is_nan(value: Option<&JsonValue>) -> bool {
    value.is_some_and(|value| has(value, "doubleValue") && number_of(value).is_nan())
}

pub(crate) fn number_of(value: &JsonValue) -> f64 {
    let raw = if has(value, "integerValue") {
        &value["integerValue"]
    } else {
        &value["doubleValue"]
    };
    match raw {
        JsonValue::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        JsonValue::String(text) => text.parse().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

pub(crate) fn integer_of(value: &JsonValue) -> Option<i64> {
    match &value["integerValue"] {
        JsonValue::Number(number) => number.as_i64(),
        JsonValue::String(text) => text.parse().ok(),
        _ => None,
    }
}

fn compare_doubles(left: f64, right: f64) -> Ordering {
    match (left.is_nan(), right.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        _ => left.partial_cmp(&right).unwrap_or(Ordering::Equal),
    }
}

fn compare_numbers(left: &JsonValue, right: &JsonValue) -> Ordering {
    if has(left, "integerValue")
        && has(right, "integerValue")
        && let (Some(a), Some(b)) = (integer_of(left), integer_of(right))
    {
        return a.cmp(&b);
    }
    compare_doubles(number_of(left), number_of(right))
}

pub(crate) fn compare_times(left: &str, right: &str) -> Ordering {
    match (Timestamp::from_wire(left), Timestamp::from_wire(right)) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        _ => left.cmp(right),
    }
}

fn text(value: &JsonValue) -> &str {
    value.as_str().unwrap_or_default()
}

fn compare_bytes(left: &str, right: &str) -> Ordering {
    match (
        Bytes::from_base64_string(left),
        Bytes::from_base64_string(right),
    ) {
        (Ok(a), Ok(b)) => a.as_slice().cmp(b.as_slice()),
        _ => left.cmp(right),
    }
}

fn compare_references(left: &str, right: &str) -> Ordering {
    let (a, b): (Vec<&str>, Vec<&str>) = (left.split('/').collect(), right.split('/').collect());
    a.iter()
        .zip(&b)
        .map(|(x, y)| x.cmp(y))
        .find(|ordering| ordering.is_ne())
        .unwrap_or_else(|| a.len().cmp(&b.len()))
}

fn compare_geo_points(left: &JsonValue, right: &JsonValue) -> Ordering {
    let part = |point: &JsonValue, name: &str| point[name].as_f64().unwrap_or(0.0);
    compare_doubles(part(left, "latitude"), part(right, "latitude"))
        .then_with(|| compare_doubles(part(left, "longitude"), part(right, "longitude")))
}

fn compare_lists(left: &[&JsonValue], right: &[&JsonValue]) -> Ordering {
    left.iter()
        .zip(right)
        .map(|(a, b)| compare_values(a, b))
        .find(|ordering| ordering.is_ne())
        .unwrap_or_else(|| left.len().cmp(&right.len()))
}

fn compare_maps(left: &JsonValue, right: &JsonValue) -> Ordering {
    let empty = serde_json::Map::new();
    let a = left["mapValue"]["fields"].as_object().unwrap_or(&empty);
    let b = right["mapValue"]["fields"].as_object().unwrap_or(&empty);
    let mut keys_a: Vec<&String> = a.keys().collect();
    let mut keys_b: Vec<&String> = b.keys().collect();
    keys_a.sort();
    keys_b.sort();
    keys_a
        .iter()
        .zip(&keys_b)
        .map(|(x, y)| x.cmp(y).then_with(|| compare_values(&a[*x], &b[*y])))
        .find(|ordering| ordering.is_ne())
        .unwrap_or_else(|| keys_a.len().cmp(&keys_b.len()))
}

pub(crate) fn compare_values(left: &JsonValue, right: &JsonValue) -> Ordering {
    let order = type_order(left);
    order.cmp(&type_order(right)).then_with(|| match order {
        NULL_ORDER => Ordering::Equal,
        1 => {
            let flag = |value: &JsonValue| value["booleanValue"].as_bool().unwrap_or(false);
            flag(left).cmp(&flag(right))
        }
        NUMBER_ORDER => compare_numbers(left, right),
        3 => compare_times(
            text(&left["timestampValue"]),
            text(&right["timestampValue"]),
        ),
        5 => text(&left["stringValue"]).cmp(text(&right["stringValue"])),
        6 => compare_bytes(text(&left["bytesValue"]), text(&right["bytesValue"])),
        7 => compare_references(
            text(&left["referenceValue"]),
            text(&right["referenceValue"]),
        ),
        8 => compare_geo_points(&left["geoPointValue"], &right["geoPointValue"]),
        9 => compare_lists(&array_values(left), &array_values(right)),
        10 => {
            let (a, b) = (vector_values(left), vector_values(right));
            a.len().cmp(&b.len()).then_with(|| compare_lists(&a, &b))
        }
        _ => compare_maps(left, right),
    })
}

pub(crate) fn values_equal(left: &JsonValue, right: &JsonValue) -> bool {
    compare_values(left, right).is_eq()
}

pub(crate) fn list_of(value: Option<&JsonValue>) -> Option<Vec<&JsonValue>> {
    value
        .filter(|value| has(value, "arrayValue"))
        .map(array_values)
}
