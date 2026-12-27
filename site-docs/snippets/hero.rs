use std::sync::Arc;

use nsh_firebase_auth::{MemoryStore, initialize_auth};
use nsh_firebase_core::{FirebaseError, FirebaseOptions, Subscription, initialize_app};
use nsh_firebase_firestore::{SnapshotListenOptions, get_firestore};
use serde_json::json;

pub async fn add_note(on_count: impl Fn(usize) + 'static) -> Result<Subscription, FirebaseError> {
    let app = initialize_app(FirebaseOptions::demo(), "[DEFAULT]")?;
    let auth = initialize_auth(&app, Arc::new(MemoryStore::new()));
    let db = get_firestore(&app, None);
    db.use_emulator("127.0.0.1", 18080, None)?;

    let watch = db.collection("notes")?.on_snapshot(
        SnapshotListenOptions::default(),
        move |snapshot| {
            if let Ok(snapshot) = snapshot {
                on_count(snapshot.size());
            }
        },
    )?;

    auth.sign_in_anonymously().await?;
    db.add_doc("notes", &json!({ "text": "Hello" })).await?;
    Ok(watch)
}
