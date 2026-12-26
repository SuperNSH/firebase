# Changelog

## [0.3.0] - 2026-12-27

### Added

- `nsh-firebase-native`, a Rust nshm that carries Google's iOS, Android and macOS SDKs behind one call and event channel. TSX apps join it with `useNative(FirebaseNative)`, Rust apps with `nsh_firebase_native::install()`. Cargo features pick the products; on Linux, Windows and the web it reports none.
- The `nsh-firebase` command (`crates/nsh-firebase-cli`): `setup` writes the app's Firebase options and flags into `nsh.json` and Android resources, vendors the Android libraries and builds or fetches the Apple archives; `check` reports what is missing, including network grants; `upload-symbols` sends Crashlytics symbols for Android and iOS.
- New products in Rust and TSX: Firebase AI Logic (with the `vertexai` aliases), Data Connect with live queries and a cache, In-App Messaging, App Distribution and Phone Number Verification.
- Full surfaces for the products 0.2.0 had: Auth (multi-factor, phone, email links, provider sign-in, action codes), the Realtime Database socket protocol with presence, transactions and offline writes, resumable Storage transfers, Functions streaming, Remote Config realtime updates and custom signals, Installations, App Check providers with auto refresh, Analytics with a persistent Measurement Protocol queue, Crashlytics error capture, and the whole Messaging API.
- Firestore live listeners over the Listen WebChannel, a local view and an offline write queue, disk persistence in NSH Storage, bundles and named queries, the persistent cache index calls, and pipelines with all 17 stages.
- A page host for the web, `web/nsh-firebase-host.js`, which runs firebase-js-sdk for Analytics, Performance, Messaging, reCAPTCHA and popup sign-in.
- macOS native support for Analytics, App Check, Crashlytics, Messaging and Installations in a bundled app; the keychain products need a signed one.
- `contract/wire.json`, the generated wire contract both languages and both native sides are checked against, and parity lists of the React Native Firebase and FlutterFire names, each decided in `docs/status`.

### Changed

- Require NSH 0.11.1.
- Firestore and Functions always run over HTTP and no longer go to a native host. Installations and Remote Config use the SDK where the native module has it and REST elsewhere.
- Pure products now need network grants for Google's hosts. [docs/migration-0.2.md](docs/migration-0.2.md) lists them and every other behavior change from 0.2.0.
- Functions uses the local emulator only for `demo-` projects.

### Fixed

- Browser sign-in (`auth-session`) works on NSH 0.11. `nsh-oauth2` brought a second `nsh-core` 0.9 into the app, so opening a session panicked and `nsh package` refused the app.

### Not verified

Real phones, FCM and APNs delivery, App Check attestation, and Analytics, Performance and Crashlytics uploads need a real Firebase project, which CI does not have. See [docs/STATUS.md](docs/STATUS.md).

## [0.2.0] - 2026-12-09

- Unified root layout: the TypeScript bindings live in `tsx/`, the demos in `examples/demo`, `examples/tsx-app` and `examples/rust-app`, and the required NSH version is 0.9.0.
- CI run [48367885670](https://github.com/SuperNSH/firebase/actions/runs/48367885670) passed every Linux, Windows, Android and web job; with GitHub's macOS runners unavailable, the macOS and iOS jobs' commands passed locally on 2026-12-09.

## [0.1.0] - 2026-11-24

- First release on crates.io.
