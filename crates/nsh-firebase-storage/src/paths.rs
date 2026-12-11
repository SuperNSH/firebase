use nsh_firebase_core::FirebaseError;

use crate::wire::{INVALID_ARGUMENT, INVALID_URL};

const FIREBASE_HOST: &str = "firebasestorage.googleapis.com";
const CLOUD_HOSTS: [&str; 2] = ["storage.googleapis.com", "storage.cloud.google.com"];

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ObjectLocation {
    pub bucket: String,
    pub path: String,
}

pub(crate) fn clean_path(path: &str) -> String {
    path.split('/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) fn child_path(parent: &str, child: &str) -> String {
    clean_path(&format!("{parent}/{child}"))
}

pub(crate) fn parent_path(path: &str) -> Option<&str> {
    if path.is_empty() {
        return None;
    }
    Some(path.rsplit_once('/').map_or("", |(parent, _)| parent))
}

pub(crate) fn last_component(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_bucket(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || "._-".contains(letter))
}

fn strip_scheme<'a>(url: &'a str, scheme: &str) -> Option<&'a str> {
    let head = url.get(..scheme.len())?;
    head.eq_ignore_ascii_case(scheme)
        .then(|| &url[scheme.len()..])
}

pub(crate) fn bucket_name(bucket_url: &str) -> Result<String, FirebaseError> {
    let name = strip_scheme(bucket_url, "gs://").unwrap_or(bucket_url);
    let name = name.trim_end_matches('/');
    if is_bucket(name) {
        return Ok(name.to_owned());
    }
    Err(FirebaseError::new(
        INVALID_ARGUMENT,
        "a bucket is a name or gs://name, without a path",
    ))
}

fn split_http(url: &str) -> Option<(String, &str)> {
    let rest = strip_scheme(url, "https://").or_else(|| strip_scheme(url, "http://"))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, rest) = rest.split_at(end);
    Some((host.to_lowercase(), rest.strip_prefix('/').unwrap_or("")))
}

fn firebase_object(rest: &str) -> Option<(&str, &str)> {
    let rest = rest.strip_prefix('v')?;
    let (version, rest) = rest.split_once("/b/")?;
    let is_version = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
    if version.is_empty() || !version.chars().all(is_version) {
        return None;
    }
    let (bucket, rest) = rest.split_once('/')?;
    match rest.split_once('/') {
        None => (rest == "o").then_some((bucket, "")),
        Some(("o", path)) => Some((bucket, path)),
        Some(_) => None,
    }
}

pub(crate) fn percent_decoded(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let high = char::from(rest.next()?).to_digit(16)?;
        let low = char::from(rest.next()?).to_digit(16)?;
        bytes.push((high * 16 + low) as u8);
    }
    Some(bytes)
}

fn http_location(url: &str, origin: &str) -> Option<ObjectLocation> {
    let (host, rest) = split_http(url)?;
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let own_host = split_http(origin).map(|(host, _)| host);
    let firebase = if host == FIREBASE_HOST || own_host.as_ref() == Some(&host) {
        firebase_object(rest)
    } else {
        None
    };
    let cloud = CLOUD_HOSTS
        .contains(&host.as_str())
        .then(|| rest.split_once('/').unwrap_or((rest, "")));
    let (bucket, path) = firebase.or(cloud).filter(|(bucket, _)| is_bucket(bucket))?;
    let path = String::from_utf8(percent_decoded(path)?).ok()?;
    Some(ObjectLocation {
        bucket: bucket.to_owned(),
        path: clean_path(&path),
    })
}

pub(crate) fn location_of(url: &str, origin: &str) -> Result<ObjectLocation, FirebaseError> {
    let gs = strip_scheme(url, "gs://")
        .map(|rest| rest.split_once('/').unwrap_or((rest, "")))
        .filter(|(bucket, _)| is_bucket(bucket))
        .map(|(bucket, path)| ObjectLocation {
            bucket: bucket.to_owned(),
            path: clean_path(path),
        });
    gs.or_else(|| http_location(url, origin))
        .ok_or_else(|| FirebaseError::new(INVALID_URL, "the URL names no Cloud Storage object"))
}
