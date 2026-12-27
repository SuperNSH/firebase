---
title: Native SDKs and web host
summary: Join the native module, run the setup command and grant network hosts.
---

## Native module

Messaging, Crashlytics, Performance, In-App Messaging, App Distribution, Phone Number Verification, App Check attestation and SDK Analytics come through `nsh-firebase-native`.

```json
{
  "dependencies": {
    "nsh-firebase": { "path": "../nsh-firebase/tsx" },
    "nsh-firebase-native": {
      "path": "../nsh-firebase/crates/nsh-firebase-native",
      "features": ["perf"]
    }
  }
}
```

Join it once, before the first product call.

```tsx
import { useNative } from "nsh-firebase/core";
import { FirebaseNative } from "nsh-firebase-native";

useNative(FirebaseNative);
```

```rust
pub fn join_native() {
    nsh_firebase_native::install();
}
```

It is safe on every target: on Linux, Windows and the web it reports no products.

Default features are `analytics`, `app-check`, `crashlytics`, `messaging` and `remote-config`. Optional ones are `perf`, `in-app-messaging`, `app-distribution`, `phone-number-verification`, `phone-auth`, `auth-ui`, `auth-session` and `secure-store`.

## The setup command

```bash
cargo install --path nsh-firebase/crates/nsh-firebase-cli
```

Put `google-services.json` and `GoogleService-Info.plist` from the Firebase console next to your app's `nsh.json`, then run:

```bash
nsh-firebase setup
nsh-firebase check
```

`setup` writes the Firebase options into the app, downloads the Android libraries for your features and, on macOS, fetches or builds the Apple archives. `--offline` writes settings only. `check` lists what is missing.

## Network grants

| Product | Hosts |
|---|---|
| Auth | `identitytoolkit.googleapis.com`, `securetoken.googleapis.com` |
| Firestore | `firestore.googleapis.com` |
| Realtime Database | `*.firebaseio.com`, `*.firebasedatabase.app` |
| Storage | `firebasestorage.googleapis.com` |

`*.googleapis.com` covers most products in one entry. The full table is in [docs/setup.md](https://github.com/SuperNSH/firebase/blob/master/docs/setup.md).

## Web page host

Analytics, Performance, Messaging, reCAPTCHA and popup sign-in on the web need the page host:

```bash
nsh-firebase setup --web-host ../nsh-firebase/web/nsh-firebase-host.js
```

Run it from your app's directory with the path to your clone. Messaging also needs a service worker that you serve. See [docs/web.md](https://github.com/SuperNSH/firebase/blob/master/docs/web.md).
