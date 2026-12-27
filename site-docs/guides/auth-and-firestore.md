---
title: Auth and Firestore
summary: Sign in with email, write and query documents, and handle errors.
---

## Sign in

The functions below take an `auth` built as in the [quick start](/firebase/latest/docs/overview/).

```tsx
import { AuthError, createUserWithEmailAndPassword, signInWithEmailAndPassword, type Auth } from "nsh-firebase/auth";

export async function signIn(auth: Auth, email: string, password: string) {
  try {
    const { user } = await signInWithEmailAndPassword(auth, email, password);
    return user.uid;
  } catch (error) {
    if (error instanceof AuthError) return error.code;
    throw error;
  }
}

export async function register(auth: Auth, email: string, password: string) {
  const { user } = await createUserWithEmailAndPassword(auth, email, password);
  return user.uid;
}
```

```rust
use nsh_firebase_auth::Auth;

pub async fn sign_in(auth: &Auth, email: &str, password: &str) -> String {
    match auth.sign_in_with_email_and_password(email, password).await {
        Ok(user) => user.uid,
        Err(error) => error.code,
    }
}

pub async fn register(auth: &Auth, email: &str, password: &str) -> String {
    match auth.create_user_with_email_and_password(email, password).await {
        Ok(user) => user.uid,
        Err(error) => error.code,
    }
}
```

## Write and query

```tsx
import {
  collection,
  doc,
  getDocs,
  orderBy,
  query,
  serverTimestamp,
  setDoc,
  type Firestore,
} from "nsh-firebase/firestore";

export async function saveNote(db: Firestore, id: string, text: string) {
  await setDoc(doc(db, "notes", id), { text, createdAt: serverTimestamp() });
}

export async function latestNotes(db: Firestore) {
  const snapshot = await getDocs(query(collection(db, "notes"), orderBy("createdAt", "desc")));
  return snapshot.docs.map((note) => note.data().text as string);
}
```

```rust
use nsh_firebase_core::FirebaseError;
use nsh_firebase_firestore::{Direction, FieldValue, Fields, Firestore, Value};

pub async fn save_note(db: &Firestore, id: &str, text: &str) -> Result<(), FirebaseError> {
    let data = Fields::from([
        ("text".to_owned(), Value::String(text.to_owned())),
        ("createdAt".to_owned(), Value::FieldValue(FieldValue::ServerTimestamp)),
    ]);
    db.doc(&format!("notes/{id}"))?.set(&data).await
}

pub async fn count_notes(db: &Firestore) -> Result<usize, FirebaseError> {
    let newest = db.collection("notes")?.order_by("createdAt", Direction::Desc)?;
    Ok(newest.get().await?.size())
}
```

## Listen

`onSnapshot` returns a function that stops the listener. The Rust `on_snapshot` returns a `Subscription` that stops when it is dropped.

## Errors

Every failure carries a stable code such as `core/unavailable` or `core/access-denied`. TSX throws `FirebaseError` or a subclass like `AuthError`; Rust returns `FirebaseError` with a `code` field. `core/access-denied` means a host is missing from `capabilities.network`.

## Persisting the session

In the Rust example `MemoryStore` forgets the user when the app closes. `EngineStore` keeps it in NSH storage.
