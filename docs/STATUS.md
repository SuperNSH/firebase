# Status

What CI runs, the last runs that passed, and what nobody has seen working. Per-product detail is in [status/](status); which code answers where is in [parity.md](parity.md).

Recorded 2026-12-12 for branch `fb/suite`. A claim here with no passing run is labelled unverified. The ledger for 0.1.0 and 0.2.0 is in `git show v0.2.0:docs/STATUS.md`.

## What CI runs

| Workflow | When | Jobs |
|---|---|---|
| `fast.yml` | every push to `fb/**`, and inside `ci.yml` | `cargo fmt`; Clippy with `-D warnings` and the workspace tests on Linux, plus `examples/rust-app`; wasm Clippy and wasm tests; the TSX package tests, `examples/tsx-app` check, build and test, and `nsh check` of `examples/demo`; the contract drift check; the parity check; the Firebase emulator suite on `demo-nsh` (Auth, Realtime Database, Storage, Firestore, Functions) |
| `native.yml` | pushes that touch the native module, `native/` or the launch scripts | the module's unit tests and the Android bridge's JVM tests; `examples/native-app` packaged and launched on the iOS simulator with and without the Apple archives, on an Android emulator with and without the vendored libraries, and on Linux, Windows, macOS and the web |
| `native-unit.yml` | pushes to `master` and `fb/**` | the Swift tests of `native/ios/NshFirebase` and the Java tests of `native/android` |
| `ci.yml` | pushes to `master` and pull requests | `fast.yml`; Rust on macOS and Windows; package and `nsh add` checks; cross-checks for iOS, the iOS simulator and Android; launches of the packaged apps on the nine targets; the demo builds, release and Pages (on `master`); the embedding hosts |
| `device-proofs.yml`, `ci-macos.yml` | by hand | push and press proofs for the embedding hosts |

## Last passing runs

| Workflow | Run | Commit | Note |
|---|---|---|---|
| Fast | [48864590510](https://github.com/SuperNSH/firebase/actions/runs/48864590510) | `04999db` | Every job passed, including the emulator suite with Firestore listeners, the demo's `nsh check` and `examples/rust-app` |
| Native unit tests | [48848879712](https://github.com/SuperNSH/firebase/actions/runs/48848879712) | `ebf3a82` | Swift and Java |
| native | [48748831922](https://github.com/SuperNSH/firebase/actions/runs/48748831922) | `42877e9` | iOS simulator, Android emulator, macOS, Linux, Windows and web launches |
| CI | [48756295179](https://github.com/SuperNSH/firebase/actions/runs/48756295179) | `021b2a7` | Every job but the `master`-only demo release |

Not yet covered by a passing run:

- Firestore disk persistence, bundles, named queries, index calls and pipelines (`e391416`, `90ee9e8`). Fast failed on `e391416`; the run for `90ee9e8` had not finished when this was written.
- Everything that `native.yml` launches since `42877e9`: real push delivery wiring on iOS and Android, the native sign-in helpers (phone, Apple, Google, Game Center, Play Games, browser sessions, secure store), In-App Messaging custom display, App Distribution, Phone Number Verification, `storage.copyUri`, and the macOS slices with their entitlement checks. Their unit tests ran in the Fast and Native unit runs above; no packaged app has passed with them.
- A macOS app with native products under a signing identity. CI has none.
- `docs/setup-ios.md` followed from a fresh clone. CI builds the archives with `scripts/native/build-apple.sh` directly, not through `nsh-firebase setup --build-apple`.

## Never verified

These need a real Firebase project, an Apple developer account or a phone, and CI has none of them:

- Real phones. Every device run is a simulator or an emulator.
- Delivery through FCM or APNs. Tests feed messages to the native side directly.
- App Check attestation: App Attest, DeviceCheck, Play Integrity and reCAPTCHA tokens, and their exchange with Google.
- Events reaching an Analytics property, traces in the Performance console, and crash reports or symbols in Crashlytics.
- Production endpoints of every pure product. Tests use the emulator suite, scripted servers and stubbed networks. The Firestore WebChannel, pipelines (which need an Enterprise database the emulator does not serve), Data Connect live queries off the desktop, AI Logic, and Remote Config's realtime stream have only been run against scripts or the emulator.
- In-App Messaging campaigns, App Distribution tester sign-in, Phone Number Verification on a SIM.
- Apple Crashlytics reports with Rust function names from a package built with symbols.

## Not possible, or only partly

| Feature | Why |
|---|---|
| Messaging, Crashlytics, Performance and In-App Messaging on Linux and Windows; Crashlytics and In-App Messaging on the web | Google ships no SDK and documents no client protocol there. They fail with `core/unavailable`. |
| Performance, SDK Analytics and Messaging on the web without the page host | They come from firebase-js-sdk through `web/nsh-firebase-host.js`. Messaging also needs a service worker the deployer serves, and a strict Content-Security-Policy must allow Google's script hosts. |
| Federated and phone sign-in on the web without the page host; full-page redirect sign-in | The page host opens a popup. `signInWithRedirect` runs the popup flow, because a redirect would restart the app. |
| Performance, In-App Messaging, App Distribution and Remote Config's SDK on macOS | The Apple SDK has no macOS build of them. Remote Config uses the pure client. |
| Phone Number Verification off Android; App Distribution off iOS | Google ships them for one platform, as React Native Firebase does. |
| A message handler on Android while the process is dead | NSH loads the app only through its view. Messages are stored and delivered at the next start. |
| Automatic capture of uncaught JS errors in Crashlytics | NSH 0.9 gives apps no hook. `captureErrors`, `CrashlyticsBoundary` and a Rust panic hook are provided. |
| Automatic HTTP traces on Android | They need Google's Gradle bytecode plugin. Explicit traces and metrics work. |
| Remote Config audiences and A/B tests off iOS and Android | They need the Analytics SDK. |
| App Check attestation on Linux and Windows | There is no attestation service. Custom and debug providers work. |
| FCM `sendMessage` | Google shut the service down. The call fails with `core/unavailable`. |
| SMS multi-factor without a reCAPTCHA page; reCAPTCHA Enterprise enforcement for email sign-in off the web | The native verifier has no multi-factor session through the contract, and Enterprise tokens need Google's mobile SDK. |
| Generated Data Connect SDKs | Google's generator has no NSH target. The typed runtime API works. |
| React Native Firebase's `metaGetAll`, `jsonGetAll` and `preferences*` | Internals of that bridge with no meaning here. |
| Sharing a keychain session with Google's Auth SDK (`useUserAccessGroup`) | Google's storage format is private. Apps using this package can share with each other. |
| Native products in a Catalyst app | NSH packages no Catalyst app. |
| On-device and hybrid AI | No NSH platform has an on-device model. `InferenceMode` exists as names only. |
| Dynamic Links, Imagen, the ML model downloader | Removed from the SDKs, or absent from both reference libraries. |
| Native macOS products in an unsigned app | The data protection keychain needs a signed app. Pure products still work. |
