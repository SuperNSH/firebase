---
title: Overview & Installation
summary: Firebase for Native Shell apps in Rust and TSX, with pure clients, a native module and a web page host.
---

## What it is

`nsh-firebase` covers Auth, Cloud Firestore, Realtime Database, Cloud Storage, Cloud Functions, Data Connect, AI Logic, Installations, Remote Config, App Check, Analytics, Performance, Cloud Messaging, Crashlytics, In-App Messaging, App Distribution and Phone Number Verification.

Three pieces answer the calls:

- **Pure clients**: Rust crates named `nsh-firebase-*` and the `nsh-firebase` TSX package. They speak HTTP and WebSocket through NSH.
- **Native module**: `nsh-firebase-native` uses Google's iOS, Android and macOS SDKs for the products that need them.
- **Page host**: `web/nsh-firebase-host.js` runs firebase-js-sdk in the browser page for web-only features.

A product that a platform cannot run fails with `core/unavailable`.

## Install

This version is not published. Some crates have no crates.io release, and the published ones are older. Clone the repository and depend on it by path.

```bash
git clone https://github.com/SuperNSH/firebase nsh-firebase
```

For TSX, run this in your app's directory:

```bash
nsh add --path ../nsh-firebase/tsx
```

For Rust, add the crates you use:

```toml
[dependencies]
nsh-firebase-core = { path = "../nsh-firebase/crates/nsh-firebase-core" }
nsh-firebase-auth = { path = "../nsh-firebase/crates/nsh-firebase-auth" }
nsh-firebase-firestore = { path = "../nsh-firebase/crates/nsh-firebase-firestore" }
serde_json = "1"
```

A Git dependency in `nsh.json` does not work, because the crates live in subdirectories. The NSH release you need is named in [nsh.json](https://github.com/SuperNSH/firebase/blob/master/nsh.json).

## Quick start

This runs against the Firebase emulator on your machine, with the made-up `demo-nsh` project. The emulator needs Java. Outside macOS with Android Studio, set `JAVA_HOME`. Start it from the clone with `bun install` and `bun run emulator:start`. If your app's `nsh.json` has a `capabilities` block, allow the emulator hosts in it:

```json
{
  "capabilities": {
    "network": { "hosts": ["127.0.0.1", "10.0.2.2"] }
  }
}
```

```tsx
import { mount, signal, Text, View } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { connectAuthEmulator, getAuth, signInAnonymously } from "nsh-firebase/auth";
import { addDoc, collection, connectFirestoreEmulator, getFirestore, onSnapshot } from "nsh-firebase/firestore";

const app = initializeApp(demoOptions());
const auth = getAuth(app);
connectAuthEmulator(auth, "http://127.0.0.1:19099");
const db = getFirestore(app);
connectFirestoreEmulator(db, "127.0.0.1", 18080);

const count = signal(0);
const notes = collection(db, "notes");
onSnapshot(notes, (snapshot) => count.set(snapshot.size));

async function addNote() {
  await signInAnonymously(auth);
  await addDoc(notes, { text: "Hello" });
}

function App() {
  return (
    <View class="flex-1 gap-4 p-4">
      <Text>{"Notes: " + count()}</Text>
      <Text role="button" onPress={addNote}>Add note</Text>
    </View>
  );
}

mount(App);
```

```rust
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
```

Call the Rust function from a task inside your app, and keep the returned `Subscription`: dropping it stops the listener.

For a real project, pass your own options to `initializeApp` or `initialize_app`, drop the emulator lines and grant Google's hosts.

## Platform support

The pure clients target iOS, Android, macOS, Linux, Windows and the web. Products that need an SDK do not reach all of them; see [Platforms and limits](/firebase/latest/docs/guides/platforms/).

## Limits

- Real phones, FCM and APNs delivery, App Check attestation and uploads to the Firebase console have never been verified. CI uses the emulator and scripted servers.
- Messaging, Crashlytics, Performance and In-App Messaging have no SDK on Linux and Windows.

Next: [Auth and Firestore](/firebase/latest/docs/guides/auth-and-firestore/).
