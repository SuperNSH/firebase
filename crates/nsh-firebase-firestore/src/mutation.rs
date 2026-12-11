use std::cmp::Ordering;

use serde_json::{Value as JsonValue, json};

use crate::{
    matcher::{LiveDoc, split_server_path, value_at},
    order::{compare_values, integer_of, is_number, list_of, number_of, values_equal},
    wire::{Object, path_from_name},
};

pub(crate) fn write_path(write: &JsonValue) -> String {
    let name = write["update"]["name"]
        .as_str()
        .or(write["delete"].as_str());
    path_from_name(name).unwrap_or_default().join("/")
}

fn set_at(fields: &mut Object, segments: &[String], value: JsonValue) {
    let Some((head, rest)) = segments.split_first() else {
        return;
    };
    if rest.is_empty() {
        fields.insert(head.clone(), value);
        return;
    }
    let slot = fields.entry(head.clone()).or_insert(JsonValue::Null);
    if !slot["mapValue"].is_object() {
        *slot = json!({ "mapValue": { "fields": {} } });
    }
    if !slot["mapValue"]["fields"].is_object() {
        slot["mapValue"]["fields"] = json!({});
    }
    if let Some(inner) = slot["mapValue"]["fields"].as_object_mut() {
        set_at(inner, rest, value);
    }
}

fn delete_at(fields: &mut Object, segments: &[String]) {
    let Some((head, rest)) = segments.split_first() else {
        return;
    };
    if rest.is_empty() {
        fields.remove(head);
        return;
    }
    let inner = fields
        .get_mut(head)
        .and_then(|value| value.get_mut("mapValue"))
        .and_then(|map| map.get_mut("fields"))
        .and_then(JsonValue::as_object_mut);
    if let Some(inner) = inner {
        delete_at(inner, rest);
    }
}

fn sum(base: &JsonValue, operand: &JsonValue) -> JsonValue {
    if let (Some(a), Some(b)) = (integer_of(base), integer_of(operand)) {
        return json!({ "integerValue": a.saturating_add(b).to_string() });
    }
    json!({ "doubleValue": number_of(base) + number_of(operand) })
}

fn elements(transform: &JsonValue, name: &str) -> Vec<JsonValue> {
    transform[name]["values"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter(|value| value.is_object())
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn transformed(transform: &JsonValue, base: Option<&JsonValue>) -> JsonValue {
    let null = json!({ "nullValue": null });
    let operand = |name: &str| {
        Some(&transform[name])
            .filter(|value| value.is_object())
            .cloned()
            .unwrap_or_else(|| null.clone())
    };
    let has = |name: &str| transform.get(name).is_some();
    if has("setToServerValue") {
        return null;
    }
    if has("increment") {
        let value = operand("increment");
        return match base.filter(|base| is_number(Some(*base))) {
            Some(base) => sum(base, &value),
            None => value,
        };
    }
    for (name, beaten) in [("maximum", Ordering::Less), ("minimum", Ordering::Greater)] {
        if !has(name) {
            continue;
        }
        let value = operand(name);
        let kept = base
            .filter(|base| is_number(Some(*base)))
            .filter(|base| compare_values(base, &value) != beaten);
        return kept.cloned().unwrap_or(value);
    }
    let existing: Vec<JsonValue> = list_of(base)
        .unwrap_or_default()
        .into_iter()
        .cloned()
        .collect();
    if has("appendMissingElements") {
        let mut values = existing;
        for element in elements(transform, "appendMissingElements") {
            if !values.iter().any(|known| values_equal(known, &element)) {
                values.push(element);
            }
        }
        return json!({ "arrayValue": { "values": values } });
    }
    if has("removeAllFromArray") {
        let removed = elements(transform, "removeAllFromArray");
        let values: Vec<JsonValue> = existing
            .into_iter()
            .filter(|known| !removed.iter().any(|gone| values_equal(gone, known)))
            .collect();
        return json!({ "arrayValue": { "values": values } });
    }
    base.cloned().unwrap_or(null)
}

pub(crate) fn apply_write(doc: Option<LiveDoc>, write: &JsonValue, path: &str) -> Option<LiveDoc> {
    let update = write.get("update").filter(|update| update.is_object())?;
    let exists = write["currentDocument"]["exists"].as_bool();
    if exists == Some(true) && doc.is_none() {
        return None;
    }
    if exists == Some(false) && doc.is_some() {
        return doc;
    }
    let given = update["fields"].as_object().cloned().unwrap_or_default();
    let mut fields = match write["updateMask"]["fieldPaths"].as_array() {
        Some(paths) => {
            let mut fields = doc
                .as_ref()
                .map(|doc| doc.fields.clone())
                .unwrap_or_default();
            for path in paths {
                let segments = split_server_path(path.as_str().unwrap_or_default());
                match value_at(&given, &segments) {
                    Some(value) => set_at(&mut fields, &segments, value.clone()),
                    None => delete_at(&mut fields, &segments),
                }
            }
            fields
        }
        None => given,
    };
    let transforms = write["updateTransforms"].as_array().into_iter().flatten();
    for transform in transforms.filter(|transform| transform.is_object()) {
        let segments = split_server_path(transform["fieldPath"].as_str().unwrap_or_default());
        let base = doc
            .as_ref()
            .and_then(|doc| value_at(&doc.fields, &segments));
        set_at(&mut fields, &segments, transformed(transform, base));
    }
    Some(LiveDoc {
        path: path.to_owned(),
        fields,
        create_time: doc.as_ref().and_then(|doc| doc.create_time.clone()),
        update_time: doc.and_then(|doc| doc.update_time),
    })
}
