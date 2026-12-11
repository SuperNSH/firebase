# Parity

Which code answers each product on each platform. The per-name decisions are in [status/](status), one file per product; `bun scripts/check-parity.ts` fails CI when a name exported by React Native Firebase (or FlutterFire, for Data Connect) has no `done` or `excluded` row there.

- **Pure** is the HTTP and WebSocket code in the `nsh-firebase-*` crates and the `nsh-firebase` TSX package. It runs on every target.
- **SDK** is Google's SDK, reached through the `nsh-firebase-native` module (`useNative` in TSX, `nsh_firebase_native::install()` in Rust) or an embedding host that registers the `firebase.*` handlers.
- **Page host** is `web/nsh-firebase-host.js`, which loads firebase-js-sdk in the browser page. See [web.md](web.md).
- **—** means the call fails with `core/unavailable`. Nothing is faked.

| Product | iOS | Android | macOS | Linux, Windows | Web | Status |
|---|---|---|---|---|---|---|
| Core | Pure | Pure | Pure | Pure | Pure | [core](status/core.md) |
| Auth | Pure; SDK for phone sign-in and the Apple, Google and Game Center sheets | Pure; SDK for phone sign-in, Credential Manager and Play Games | Pure | Pure | Pure; page host for popups and reCAPTCHA | [auth](status/auth.md) |
| Cloud Firestore | Pure | Pure | Pure | Pure | Pure | [firestore](status/firestore.md) |
| Realtime Database | Pure | Pure | Pure | Pure | Pure | [database](status/database.md) |
| Cloud Storage | Pure; SDK copies `ph://` files | Pure; SDK copies `content://` files | Pure | Pure | Pure | [storage](status/storage.md) |
| Cloud Functions | Pure | Pure | Pure | Pure | Pure | [functions](status/functions.md) |
| Data Connect | Pure | Pure | Pure | Pure | Pure | [data-connect](status/data-connect.md) |
| Firebase AI Logic | Pure | Pure | Pure | Pure | Pure | [ai](status/ai.md) |
| Installations | SDK | SDK | SDK in a signed app, else pure | Pure | Pure | [installations](status/installations.md) |
| Remote Config | SDK, else pure | SDK, else pure | Pure | Pure | Pure | [remote-config](status/remote-config.md) |
| App Check | SDK attestation; custom and debug providers everywhere | SDK attestation | SDK attestation in a signed app | Custom and debug providers | Page host for reCAPTCHA; custom and debug | [app-check](status/app-check.md) |
| Analytics | SDK | SDK | SDK in a bundled app | Measurement Protocol queue | Page host, or the queue | [analytics](status/analytics.md) |
| Performance | SDK | SDK, explicit traces only | Local records | Local records | Page host | [perf](status/perf.md) |
| Cloud Messaging | SDK | SDK | SDK in a signed app | — | Page host and a service worker | [messaging](status/messaging.md) |
| Crashlytics | SDK | SDK | SDK in a bundled app | — | — | [crashlytics](status/crashlytics.md) |
| In-App Messaging | SDK | SDK | — | — | — | [in-app-messaging](status/in-app-messaging.md) |
| App Distribution | SDK | — | — | — | — | [app-distribution](status/app-distribution.md) |
| Phone Number Verification | — | SDK | — | — | — | [phone-number-verification](status/phone-number-verification.md) |

"Local records" means the client keeps the last 500 traces and metrics and hands them to a `transport` you give it; Firebase has no public API to send them to. An SDK cell needs the app to use `nsh-firebase-native` with the matching feature (see [setup.md](setup.md)); Installations comes with every build of the module. Without the module or the feature, the product falls back to pure where a pure client exists, and fails with `core/unavailable` where none does.

On macOS, the native products run only in a bundled app (`nsh package`), and App Check, Installations and Messaging also need a signed app with keychain access groups, because their SDKs keep state in the data protection keychain. An unsigned or unbundled app reports those products as unavailable and uses the pure clients.

The table says what the code does. What CI has run, and what has never been seen working, is in [STATUS.md](STATUS.md).
