use nsh_firebase_core::{
    FirebaseError,
    error::{NETWORK, TIMEOUT},
};
use serde_json::Value as JsonValue;

use crate::wire::{
    ABORTED, CANCELLED, DEADLINE_EXCEEDED, FAILED_PRECONDITION, INTERNAL, INVALID_ARGUMENT_CODE,
    RESOURCE_EXHAUSTED, UNAUTHENTICATED, UNAVAILABLE, UNKNOWN,
};

const TRANSIENT: [&str; 8] = [
    ABORTED,
    CANCELLED,
    DEADLINE_EXCEEDED,
    INTERNAL,
    RESOURCE_EXHAUSTED,
    UNAUTHENTICATED,
    UNAVAILABLE,
    UNKNOWN,
];

pub(crate) fn transient(error: &FirebaseError) -> bool {
    let code = error.code.as_str();
    if code.starts_with("firestore/") {
        return TRANSIENT.contains(&code);
    }
    !code.starts_with("core/") || code == NETWORK || code == TIMEOUT
}

pub(crate) fn offline(error: &FirebaseError) -> bool {
    [NETWORK, TIMEOUT, UNAVAILABLE].contains(&error.code.as_str())
}

pub(crate) fn transaction_closed(error: &FirebaseError) -> bool {
    [INVALID_ARGUMENT_CODE, ABORTED, FAILED_PRECONDITION].contains(&error.code.as_str())
        && error.message.to_lowercase().contains("transaction")
}

pub(crate) fn increment_targets(writes: &[JsonValue]) -> Vec<String> {
    writes
        .iter()
        .filter(|write| {
            write["updateTransforms"].as_array().is_some_and(|list| {
                list.iter()
                    .any(|transform| transform.get("increment").is_some())
            })
        })
        .filter_map(|write| write["update"]["name"].as_str().map(str::to_owned))
        .collect()
}

pub(crate) fn creates(writes: &[JsonValue]) -> bool {
    writes
        .iter()
        .any(|write| write["currentDocument"]["exists"] == false)
}

pub(crate) fn applied(targets: &[String], before: &JsonValue, now: &JsonValue) -> bool {
    !targets.iter().any(|name| before[name] == now[name])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_lost_network_keeps_a_write_and_a_refusal_ends_it() {
        for code in [
            "core/network",
            "core/timeout",
            "firestore/unavailable",
            "firestore/deadline-exceeded",
            "auth/network-request-failed",
        ] {
            assert!(transient(&FirebaseError::new(code, "")), "{code}");
        }
        for code in [
            "firestore/permission-denied",
            "firestore/invalid-argument",
            "firestore/not-found",
            "firestore/already-exists",
            "core/access-denied",
            "core/app-deleted",
        ] {
            assert!(!transient(&FirebaseError::new(code, "")), "{code}");
        }
    }

    #[test]
    fn only_an_increment_needs_a_transaction() {
        let write = |transform: JsonValue| json!({ "update": { "name": "n" }, "updateTransforms": [transform] });
        let add = write(json!({ "fieldPath": "a", "increment": { "integerValue": "1" } }));
        let stamp = write(json!({ "fieldPath": "a", "setToServerValue": "REQUEST_TIME" }));
        assert_eq!(increment_targets(&[add]), ["n"]);
        assert!(increment_targets(&[stamp]).is_empty());
    }

    #[test]
    fn a_document_nothing_changed_means_the_commit_never_landed() {
        let targets = vec!["a".to_owned(), "b".to_owned()];
        let before = json!({ "a": "1", "b": null });
        assert!(applied(&targets, &before, &json!({ "a": "2", "b": "2" })));
        assert!(!applied(&targets, &before, &json!({ "a": "1", "b": "2" })));
        assert!(!applied(&targets, &before, &json!({ "a": "2", "b": null })));
    }
}
