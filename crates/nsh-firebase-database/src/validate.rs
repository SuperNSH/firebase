use nsh_firebase_core::{FirebaseError, wire_gen::codes::database as codes};
use serde_json::Value as Json;

use crate::node::{PRIORITY, Path, overlaps, parse_path};

const MAX_DEPTH: usize = 32;
const MAX_STRING_BYTES: usize = 10 * 1024 * 1024;
const INFO: &str = ".info";

pub(crate) fn invalid_argument(message: &str) -> FirebaseError {
    FirebaseError::new(codes::INVALID_ARGUMENT, message)
}

fn is_plain_key(key: &str) -> bool {
    let forbidden =
        |c: char| matches!(c, '.' | '#' | '$' | '/' | '[' | ']') || c.is_ascii_control();
    !key.is_empty() && !key.contains(forbidden)
}

pub(crate) fn readable(path: Path) -> Result<Path, FirebaseError> {
    let named = match path.split_first() {
        Some((first, rest)) if first == INFO => rest,
        _ => &path[..],
    };
    if named.iter().all(|key| is_plain_key(key)) {
        return Ok(path);
    }
    Err(invalid_argument("a path cannot hold . # $ [ or ]"))
}

pub(crate) fn writable(path: Path) -> Result<Path, FirebaseError> {
    if path.first().is_some_and(|first| first == INFO) {
        return Err(invalid_argument(".info is read-only"));
    }
    readable(path)
}

pub(crate) fn valid_priority(priority: &Json) -> Result<(), FirebaseError> {
    match priority {
        Json::Null | Json::String(_) | Json::Number(_) => Ok(()),
        Json::Object(entries) if entries.contains_key(".sv") => Ok(()),
        _ => Err(invalid_argument(
            "a priority is a string, a finite number, a server value or null",
        )),
    }
}

pub(crate) fn valid_value(value: &Json) -> Result<(), FirebaseError> {
    valid_at(value, 0)
}

fn valid_at(value: &Json, depth: usize) -> Result<(), FirebaseError> {
    if depth > MAX_DEPTH {
        return Err(invalid_argument("a value is at most 32 levels deep"));
    }
    match value {
        Json::String(text) if text.len() > MAX_STRING_BYTES => {
            Err(invalid_argument("a string is at most 10 MB"))
        }
        Json::Array(items) => items.iter().try_for_each(|item| valid_at(item, depth + 1)),
        Json::Object(entries) => entries
            .iter()
            .try_for_each(|(key, child)| match key.as_str() {
                PRIORITY => valid_priority(child),
                ".sv" => Ok(()),
                key if key == ".value" || is_plain_key(key) => valid_at(child, depth + 1),
                _ => Err(invalid_argument(
                    "a key cannot be empty or hold . # $ / [ or ]",
                )),
            }),
        _ => Ok(()),
    }
}

pub(crate) fn valid_update(values: &Json) -> Result<(), FirebaseError> {
    let Json::Object(entries) = values else {
        return Err(invalid_argument(
            "an update is an object of paths and values",
        ));
    };
    let mut paths: Vec<Path> = Vec::new();
    for (key, value) in entries {
        let path = parse_path(key);
        let named = match path.split_last() {
            Some((last, rest)) if last == PRIORITY => rest,
            _ => &path[..],
        };
        if path.is_empty() || !named.iter().all(|key| is_plain_key(key)) {
            return Err(invalid_argument("an update holds an invalid path"));
        }
        if paths.iter().any(|other| overlaps(other, &path)) {
            return Err(invalid_argument(
                "an update holds a path inside another of its paths",
            ));
        }
        if named.len() == path.len() {
            valid_value(value)?;
        } else {
            valid_priority(value)?;
        }
        paths.push(path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_path_holds_plain_keys() {
        assert!(readable(parse_path("a/b c")).is_ok());
        assert!(readable(parse_path(".info/connected")).is_ok());
        for path in ["a.b", "a/#", "$x", "a[0]", "a/.priority"] {
            let error = readable(parse_path(path)).unwrap_err();
            assert_eq!(error.code, "database/invalid-argument", "{path}");
        }
        assert!(writable(parse_path(".info/connected")).is_err());
    }

    #[test]
    fn a_value_holds_plain_keys_a_priority_and_server_values() {
        assert!(valid_value(&json!({ "a": [1, { ".sv": "timestamp" }], ".priority": 2 })).is_ok());
        for value in [
            json!({ "a/b": 1 }),
            json!({ "": 1 }),
            json!({ ".priority": true }),
        ] {
            assert!(valid_value(&value).is_err());
        }
        let deep = (0..40).fold(json!(1), |inner, _| json!({ "a": inner }));
        assert!(valid_value(&deep).is_err());
    }

    #[test]
    fn an_update_holds_separate_paths() {
        assert!(valid_update(&json!({ "a/b": 1, "a/c": null, "d/.priority": 3 })).is_ok());
        for values in [
            json!(1),
            json!({ "a": 1, "a/b": 2 }),
            json!({ "/": 1 }),
            json!({ "a": { "b.c": 1 } }),
        ] {
            assert!(valid_update(&values).is_err());
        }
    }
}
