use std::{fs, path::Path};

use serde_json::Value;

use crate::{
    paths::{child_path, clean_path, last_component, location_of, parent_path},
    strings::{StringFormat, string_data},
    wire::{ListResult, map_status_error},
};

const ORIGIN: &str = "http://127.0.0.1:19199";

fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    fs::read_to_string(path).unwrap()
}

fn vectors(kind: &str) -> Vec<Value> {
    let text = read("contract/engine-vectors/storage/vectors.json");
    let vectors: Value = serde_json::from_str(&text).unwrap();
    vectors[kind].as_array().unwrap().clone()
}

fn text<'a>(vector: &'a Value, key: &str) -> &'a str {
    vector[key]
        .as_str()
        .unwrap_or_else(|| panic!("{vector} has no {key}"))
}

#[test]
fn the_type_script_copy_of_the_vectors_is_the_same() {
    let copy = read("examples/tsx-app/tests/contract/storage-vectors.ts");
    let copy = copy
        .trim_end()
        .strip_prefix("export const VECTORS = ")
        .and_then(|copy| copy.strip_suffix(';'))
        .unwrap();
    let copy: Value = serde_json::from_str(copy).unwrap();
    let vectors: Value =
        serde_json::from_str(&read("contract/engine-vectors/storage/vectors.json")).unwrap();
    assert_eq!(copy, vectors);
}

#[test]
fn urls_name_their_bucket_and_path() {
    for vector in vectors("urls") {
        let url = text(&vector, "url");
        match location_of(url, ORIGIN) {
            Ok(location) => {
                assert_eq!(location.bucket, text(&vector, "bucket"), "{url}");
                assert_eq!(location.path, text(&vector, "path"), "{url}");
            }
            Err(error) => assert_eq!(error.code, text(&vector, "code"), "{url}"),
        }
    }
}

#[test]
fn references_know_their_parent_name_and_children() {
    for vector in vectors("refs") {
        let path = clean_path(text(&vector, "path"));
        assert_eq!(path, text(&vector, "fullPath"));
        assert_eq!(last_component(&path), text(&vector, "name"));
        assert_eq!(parent_path(&path), vector["parent"].as_str());
        assert_eq!(
            child_path(&path, text(&vector, "child")),
            text(&vector, "childPath")
        );
    }
}

#[test]
fn strings_decode_by_their_format() {
    for vector in vectors("strings") {
        let format = match text(&vector, "format") {
            "base64" => StringFormat::Base64,
            "base64url" => StringFormat::Base64Url,
            "data_url" => StringFormat::DataUrl,
            _ => StringFormat::Raw,
        };
        match string_data(text(&vector, "text"), format) {
            Ok(data) => {
                assert_eq!(data.bytes, text(&vector, "decoded").as_bytes(), "{vector}");
                assert_eq!(data.content_type.as_deref(), vector["contentType"].as_str());
            }
            Err(error) => assert_eq!(error.code, text(&vector, "code"), "{vector}"),
        }
    }
}

#[test]
fn statuses_map_to_their_codes() {
    for vector in vectors("statuses") {
        let status = vector["status"].as_u64().unwrap() as u16;
        let error = map_status_error(status, "a", text(&vector, "body"));
        assert_eq!(error.code, text(&vector, "code"), "{vector}");
    }
}

#[test]
fn list_pages_skip_what_is_not_an_object() {
    for vector in vectors("lists") {
        let page = ListResult::parse(&vector["page"]);
        assert_eq!(serde_json::json!(page.prefixes), vector["prefixes"]);
        assert_eq!(serde_json::json!(page.items), vector["items"]);
        assert_eq!(
            page.next_page_token.as_deref(),
            vector["nextPageToken"].as_str()
        );
    }
}
