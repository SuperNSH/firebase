# Changelog

## [0.4.3] - 2026-12-31

- Require NSH 0.12.0.
- Use `nsh-secure-storage` 0.6.1.

## [0.4.2] - 2026-12-31

- Require NSH 0.12.0.
- Handle NSH 0.12's shared request body in performance monitoring and tests.

## [0.4.1] - 2026-12-30

- Require NSH 0.12.0.

## [0.4.0] - 2026-12-28

### Breaking changes

- Rust: `OAuthCredential` has a new public field `authorization_code`, `StreamRequest` has `idle_timeout`, and the generated auth wire structs have new fields.
- Rust: `use_user_access_group` is async.
- Sign in with Apple always sends a nonce and keeps the name parts apart instead of putting the full name into `givenName`.
- `verifyPhone` waits at least 120 seconds, Game Center gives up after 300 seconds, and a database listener can end as revoked.
- Firestore writes made without a connection stay queued and are sent later instead of failing, and `get` falls back to the saved cache. Saved data moves to new storage keys. Writes saved by 0.3.0 carry no user, so the first user after the update sends them.
- Database: `setPersistenceCacheSizeBytes` refuses more than 2 MB (was 100 MB).
- AI: `ONLY_ON_DEVICE` and `PREFER_ON_DEVICE` take effect. Without a model `ONLY_ON_DEVICE` fails.
- Web: calls the JS SDK does not have answer `core/unavailable`. Android: stopping an unknown trace or metric answers `perf/sdk-error`.
- CLI: `check` is stricter about entitlements, schemes and the Android bridge archive. `setup` writes entitlements and claims schemes.
- `nsh.aar` is no longer in the repository: run `tools/fetch-nsh-embed.sh android` before building the legacy Android host.
- iOS: every app that links the native module carries a photo library usage text. An app's own text in `nsh.json` wins.

### Sign-in

- GitHub, Microsoft, and Google without a native sheet sign in through the browser on iOS, Android, macOS, Windows and Linux (feature `auth-session`). On Windows and Linux the `app-<app id>` scheme must be in `nsh.json` `schemes`.
- Apple signs in only through the native sheet (iOS, and macOS with `macos_apple_sign_in`). Facebook has no sign-in on native platforms. Both answer `core/unavailable` elsewhere.
- `verifyPhone`, and popup and link on the web, use the `Auth` instance that asked.
- Game Center answers every call and shows its screen on macOS.
- `useUserAccessGroup` shares sessions through a Keychain access group. It needs the entitlement and secure-store persistence.
- Web: email and password flows send a reCAPTCHA Enterprise token when the project asks for one.

### Data

- Firestore writes go out one at a time, in order. A lost reply does not apply a create or an increment twice. Cache and queue are kept per user, and `cacheSizeBytes` is honoured up to 2 MiB.
- Database, Firestore and Data Connect caches share one byte budget.
- Database: `forceLongPolling` works on native platforms.
- Storage: iOS `copyUri` handles `ph://` and `file://`. TSX `putFile` and `writeToFile` move files in chunks with the native module.
- Storage: TSX `writeToFile` writes `<path>.part` and renames it after the last byte, so the app needs write access to the folder. A failed download keeps the old file.
- Functions and AI: Rust streams wait for the request's timeout between reads.
- Remote Config: a fetch sends app version, build, package name and OS version, and works on macOS.

### Other

- Android: App Distribution works in tester builds, and `updateIfNewReleaseAvailable` is new.
- In-app messages show images on Android and iOS.
- CLI: `setup` and `check` handle macOS, and `upload-symbols macos` is new.
- The web page host also allows `*.google-analytics.com`.

### Known limits

- No Apple archives are published yet: build them with `nsh-firebase setup --build-apple`. New Swift code reaches an app only that way.
- Long polling is not on the web. reCAPTCHA Enterprise is web only and not used for phone sign-in. On-device AI is text only.
- Two web tabs share one saved write queue, so both can send the same write.
- Rust streaming connections are not checked against the app's network grant.
- Not tested against a real Firebase project: sign-in, push delivery, phone sign-in, tester sign-in, keychain sharing, and queued writes.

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
