# Setup

How to add Firebase to a Native Shell app from a clone of this repository. Needs NSH 0.11.1 or later.

Nothing from this version is on crates.io or in an nshm registry yet: the seven new crates (`nsh-firebase-ai`, `-data-connect`, `-in-app-messaging`, `-app-distribution`, `-phone-number-verification`, `-native`, `-cli`) have no published name, and the 0.2.0 crates on crates.io lack everything added since. Until a release, every install below is a local `path`. A Git dependency in `nsh.json` does not work: NSH installs the root of a Git repository, and the crates here live in subdirectories.

```sh
git clone https://github.com/SuperNSH/firebase nsh-firebase
```

## 1. The pure products

A TSX app depends on the package in `tsx/`:

```json
{
  "dependencies": {
    "nsh-firebase": { "path": "../nsh-firebase/tsx" }
  }
}
```

A Rust app adds the crates it uses:

```toml
[dependencies]
nsh-firebase-core = { path = "../nsh-firebase/crates/nsh-firebase-core" }
nsh-firebase-auth = { path = "../nsh-firebase/crates/nsh-firebase-auth" }
nsh-firebase-firestore = { path = "../nsh-firebase/crates/nsh-firebase-firestore" }
```

That is all Auth, Firestore, Realtime Database, Storage, Functions, Data Connect, AI, Installations and Remote Config need, on every target. Each one still needs its network grant (section 4).

## 2. The native module

Messaging, Crashlytics, Performance, In-App Messaging, App Distribution, Phone Number Verification, App Check attestation, SDK Analytics, and the native sign-in helpers come from Google's iOS, Android and macOS SDKs. They are in a second package, `crates/nsh-firebase-native`, which the app joins to `nsh-firebase` once.

```json
{
  "dependencies": {
    "nsh-firebase": { "path": "../nsh-firebase/tsx" },
    "nsh-firebase-native": {
      "path": "../nsh-firebase/crates/nsh-firebase-native",
      "features": ["perf", "in-app-messaging"]
    }
  }
}
```

```tsx
import { initializeApp, useNative } from "nsh-firebase/core";
import { FirebaseNative } from "nsh-firebase-native";

useNative(FirebaseNative);
const app = initializeApp(options);
```

In Rust, call `nsh_firebase_native::install()` before the first product call.

`useNative` is safe on every target. On Linux, Windows and the web the module registers and reports no products, so every call goes on to the pure client or fails with `core/unavailable`. A call made before `useNative` uses the next tier; a second `useNative` replaces the module.

The default features are `analytics`, `app-check`, `crashlytics`, `messaging` and `remote-config`. Installations is always in.

| Feature | Gives | Platforms |
|---|---|---|
| `analytics` | Firebase Analytics SDK | iOS, Android, macOS |
| `app-check` | App Attest, DeviceCheck, Play Integrity, reCAPTCHA providers | iOS, Android, macOS |
| `crashlytics` | Crashlytics, with the NDK library on Android | iOS, Android, macOS |
| `messaging` | FCM and APNs, background delivery | iOS, Android, macOS |
| `remote-config` | Remote Config SDK, with audiences and A/B | iOS, Android |
| `perf` | Performance SDK | iOS, Android |
| `in-app-messaging` | In-App Messaging | iOS, Android |
| `app-distribution` | App Distribution tester sign-in and updates | iOS |
| `phone-number-verification` | Firebase Phone Number Verification | Android |
| `phone-auth` | SMS verification through FirebaseAuth | iOS, Android |
| `auth-ui` | Sign in with Apple, Google, Game Center and Play Games sheets | iOS, Android |
| `auth-session` | Browser sign-in sessions for OAuth providers | every target but the web |
| `secure-store` | Keeps the Auth session in the system's secure storage | every target but the web |

## 3. The `nsh-firebase` command

`nsh-firebase` writes the app's Firebase settings and fetches the native libraries. Install it from the clone:

```sh
cargo install --path nsh-firebase/crates/nsh-firebase-cli
```

In the directory that holds the app's `nsh.json`, with `google-services.json` and `GoogleService-Info.plist` from the Firebase console next to it:

```sh
nsh-firebase setup
nsh-firebase check
```

`setup` does this:

- Reads the features from the `nsh-firebase-native` entry in `nsh.json` or `Cargo.toml`; `--feature` adds more.
- Turns `GoogleService-Info.plist` into `NSHFirebaseOptions` under `ios.infoPlist` and `macos.infoPlist` in `nsh.json`, and `google-services.json` into `android/res/values/nsh_firebase.xml`. Neither file is copied into the app.
- Claims the URL scheme that phone sign-in returns to (built from the app id) when `phone-auth` is on.
- Turns the keys of a `firebase.json` next to `nsh.json` (the same keys React Native Firebase reads, such as `analytics_auto_collection_enabled` and `crashlytics_auto_collection_enabled`) into Info.plist keys, Android resources and manifest metadata.
- Downloads the Android libraries for the chosen features from Google's Maven repository and Maven Central into the app (`--repository` names another).
- On macOS, fetches or builds the Apple archives (see [setup-ios.md](setup-ios.md)).
- With `--web-host <path to web/nsh-firebase-host.js>`, copies the page host into the app and sets `web.host` and `web.connect` (see [web.md](web.md)).

`--offline` writes the settings and downloads nothing.

`check` lists what is still missing and exits non-zero when anything is: the Android config, a vendored library, the Apple archives, a URL scheme, a network grant for a product the sources import.

Per platform: [setup-ios.md](setup-ios.md) (iOS and macOS), [setup-android.md](setup-android.md), [web.md](web.md). Linux and Windows need nothing beyond sections 1 and 4.

## 4. Network grants

NSH refuses any host the app does not list in `capabilities.network.hosts`, and a refused request fails with `core/access-denied`. The streaming connections of the Rust crates (Realtime Database, Firestore listeners, streamed function and AI calls, AI Live, Data Connect subscriptions and Remote Config real-time updates) are not checked against this list yet; those of the TSX package are. Grant the hosts of the products you use. The SDKs reached through the native module make their own requests and need no grant.

| Product | Hosts |
|---|---|
| Auth | `identitytoolkit.googleapis.com`, `securetoken.googleapis.com` |
| Cloud Firestore | `firestore.googleapis.com` |
| Realtime Database | `*.firebaseio.com` and `*.firebasedatabase.app` (the server can move a client to another host of the same domain) |
| Cloud Storage | `firebasestorage.googleapis.com` |
| Cloud Functions | `<region>-<project id>.cloudfunctions.net`, or your custom domain |
| Data Connect | `firebasedataconnect.googleapis.com` |
| Firebase AI Logic | `firebasevertexai.googleapis.com` |
| Installations | `firebaseinstallations.googleapis.com` |
| Remote Config | `firebaseinstallations.googleapis.com`, `firebaseremoteconfig.googleapis.com`, and `firebaseremoteconfigrealtime.googleapis.com` for `onConfigUpdate` |
| App Check (debug and reCAPTCHA exchange) | `firebaseappcheck.googleapis.com` |
| Analytics (Measurement Protocol) | `www.google-analytics.com` |
| The emulator suite | `127.0.0.1`; on Android also `10.0.2.2`, which `connectEmulator` uses for a loopback host |

`"*.googleapis.com"` covers most of the table in one entry.

An app that runs inside an embedding host, or on the web with the page host, also grants `"host": ["firebase.*"]` in `capabilities`, so it may call the host.

## Embedding hosts

A host app that embeds NSH can answer the `firebase.*` calls itself, as `examples/host-ios` and `examples/host-android` do with `native/ios/NshFirebase` and `native/android`. The package asks the host once for `firebase.core.capabilities`; a 0.2.0 host that does not know that name still gets every call. The native module wins over a host for the products it lists.
