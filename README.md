# nsh-firebase

Firebase for [Native Shell](https://nsh.dev) apps, in Rust and in TSX. Both languages have the same calls, error codes and behavior, checked against one wire contract (`contract/wire.json`) and shared test vectors.

Products: Auth, Cloud Firestore, Realtime Database, Cloud Storage, Cloud Functions, Data Connect, Firebase AI Logic, Installations, Remote Config, App Check, Analytics, Performance, Cloud Messaging, Crashlytics, In-App Messaging, App Distribution and Phone Number Verification.

Three pieces answer the calls:

- **The pure clients**: the `nsh-firebase-*` crates and the `nsh-firebase` TSX package. They speak Google's HTTP and WebSocket protocols over NSH's `fetch` and `WebSocket` and run on every NSH target: iOS, Android, macOS, Linux, Windows and the web. Auth, Firestore, Realtime Database, Storage, Functions, Data Connect and AI run here everywhere.
- **The native module**, `crates/nsh-firebase-native`: Google's iOS, Android and macOS SDKs for the products that need them, such as Messaging, Crashlytics, Performance and App Check attestation. An app joins it with one call.
- **The page host**, `web/nsh-firebase-host.js`: firebase-js-sdk in the browser page, for Analytics, Performance, Messaging, reCAPTCHA and popup sign-in on the web.

A product a platform cannot run fails with `core/unavailable`. Nothing is faked. [docs/parity.md](docs/parity.md) has the table of which piece answers each product on each platform.

## Install

Needs NSH 0.11.0 or later. This version is not published: seven of its crates have no crates.io release and the 0.2.0 crates lack most of it. Clone the repository and depend on it by path:

```sh
git clone https://github.com/SuperNSH/firebase nsh-firebase
```

```json
{
  "dependencies": {
    "nsh-firebase": { "path": "../nsh-firebase/tsx" },
    "nsh-firebase-native": { "path": "../nsh-firebase/crates/nsh-firebase-native" }
  },
  "capabilities": {
    "network": { "hosts": ["*.googleapis.com"] }
  }
}
```

```tsx
import { initializeApp, useNative } from "nsh-firebase/core";
import { FirebaseNative } from "nsh-firebase-native";

useNative(FirebaseNative);
const app = initializeApp(options);
```

Leave out `nsh-firebase-native` if the app uses only the pure products. Then run `nsh-firebase setup` in the app's directory to write the Firebase options and fetch the native libraries. [docs/setup.md](docs/setup.md) covers the features, the command and the network grant each product needs; [docs/setup-ios.md](docs/setup-ios.md) covers building the Apple archives from source, [docs/setup-android.md](docs/setup-android.md) the Android library, and [docs/web.md](docs/web.md) the page host.

## Native SDK versions and optional products

Every native SDK version is pinned in one place per platform:

| Platform / layer | Upstream SDK | Version | Where it is pinned |
|---|---|---|---|
| iOS 15+ and macOS 14+ | `firebase-ios-sdk` (SwiftPM) | `13.1.1` (archive `13.1.1-6739d6885dc1`) | `native/ios/NshFirebase/Package.swift`, `crates/nsh-firebase-native/apple.version` |
| Android (minSdk 26, compileSdk 35) | `com.google.firebase:firebase-bom` | `35.1.0` | `native/android/bridge/build.gradle`, `crates/nsh-firebase-cli/src/features.rs` |
| Web page host | `firebase-js-sdk` | `13.5.0` | `web/nsh-firebase-host.js` |
| Android Maven vendoring | `nsh-native-deps` (`maven` feature) | `0.2` | `crates/nsh-firebase-cli/Cargo.toml` |
| Native platform helpers | `nsh-extra` (`push`), `nsh-oauth2`, `nsh-secure-storage` | `0.11.0`, `0.3`, `0.2` | `crates/nsh-firebase-native/Cargo.toml` |

`nsh-firebase-native` enables `analytics`, `app-check`, `crashlytics`, `messaging` and `remote-config` by default (`installations` and `play-services-base:18.10.1` are always included). All other native products are optional features so apps only link and vendor what they use:

| Feature | Default | Platforms | Android Maven artifacts vendored via `nsh-native-deps` |
|---|---|---|---|
| *(always)* | yes | iOS, Android, macOS | `com.google.firebase:firebase-installations:20.0.0`, `com.google.android.gms:play-services-base:18.10.1` |
| `analytics` | yes | iOS, Android, macOS | `com.google.firebase:firebase-analytics:24.0.0` |
| `app-check` | yes | iOS, Android, macOS | `firebase-appcheck:20.0.0`, `-debug:20.0.0`, `-playintegrity:20.0.0`, `-recaptcha:20.0.0` |
| `crashlytics` | yes | iOS, Android, macOS | `firebase-crashlytics:21.0.1`, `firebase-crashlytics-ndk:21.0.1` |
| `messaging` | yes | iOS, Android, macOS | `com.google.firebase:firebase-messaging:26.0.1` |
| `remote-config` | yes | iOS, Android | `com.google.firebase:firebase-config:24.0.1` |
| `perf` | no | iOS, Android | `com.google.firebase:firebase-perf:23.0.1` |
| `in-app-messaging` | no | iOS, Android | `com.google.firebase:firebase-inappmessaging:23.0.0` |
| `app-distribution` | no | iOS | *(iOS only: `FirebaseAppDistribution-Beta`)* |
| `phone-number-verification` | no | Android | `com.google.firebase:firebase-pnv:17.0.0` |
| `phone-auth` | no | iOS, Android | `com.google.firebase:firebase-auth:25.0.0` |
| `auth-ui` | no | iOS, Android | `androidx.credentials:credentials:1.5.0`, `-play-services-auth:1.5.0`, `play-services-games-v2:22.1.0`, `googleid:1.1.1` |
| `auth-session` | no | iOS, Android, macOS, Linux, Windows | *(Rust `nsh-oauth2`)* |
| `secure-store` | no | iOS, Android, macOS, Linux, Windows | *(Rust `nsh-secure-storage`)* |

Enable optional features on `nsh-firebase-native` in `nsh.json` (TSX) or `Cargo.toml` (Rust), or turn off defaults to keep only what you need:

```json
{
  "dependencies": {
    "nsh-firebase-native": {
      "path": "../nsh-firebase/crates/nsh-firebase-native",
      "defaultFeatures": false,
      "features": ["analytics", "crashlytics", "perf", "phone-auth", "auth-ui"]
    }
  }
}
```

```toml
[dependencies]
nsh-firebase-native = { path = "../nsh-firebase/crates/nsh-firebase-native", default-features = false, features = ["analytics", "crashlytics", "perf"] }
```

On Android, `nsh-firebase setup` uses `nsh-native-deps` (`maven`) to resolve, verify and vendor only the AARs and JARs for your enabled features into `android/maven/` (preserving any non-Firebase coordinates already in `android/maven/maven.json`). By default it queries Google Maven and Maven Central; pass `--repository <url>` (repeatable) to use custom or mirror Maven repositories, and `--feature <name>` to include extra features:

```sh
nsh-firebase setup --feature perf --repository https://maven.example.com/releases
```

On macOS and iOS, `nsh-firebase setup --build-apple` builds the `firebase-ios-sdk` `13.1.1` archives from source, or set `NSH_FIREBASE_APPLE_DIR` to a prebuilt archive directory.

The TSX imports are `nsh-firebase` and the subpaths `nsh-firebase/core`, `/auth`, `/firestore`, `/database`, `/storage`, `/functions`, `/data-connect`, `/ai`, `/vertexai`, `/installations`, `/remote-config`, `/app-check`, `/analytics`, `/perf`, `/monitor`, `/messaging`, `/crashlytics`, `/in-app-messaging`, `/app-distribution` and `/phone-number-verification`.

Coming from 0.2.0: [docs/migration-0.2.md](docs/migration-0.2.md). From React Native Firebase: [docs/migration-rnfirebase.md](docs/migration-rnfirebase.md).

## Try the demo

The demo in `examples/demo` has screens for Auth, Realtime Database, Storage, Messaging, Analytics and Performance, running on the pure clients against the `demo-nsh` emulator project. These builds come from `master` and do not include the native module yet. Open it on the web at https://supernsh.github.io/firebase/, or download a build of the latest `master`:

| Platform | Download |
|---|---|
| macOS (Apple silicon) | [firebase-demo-macos-arm64.zip](https://github.com/SuperNSH/firebase/releases/latest/download/firebase-demo-macos-arm64.zip) |
| macOS (Intel) | [firebase-demo-macos-x86_64.zip](https://github.com/SuperNSH/firebase/releases/latest/download/firebase-demo-macos-x86_64.zip) |
| Linux x86_64 | [firebase-demo-linux-x86_64.tar.gz](https://github.com/SuperNSH/firebase/releases/latest/download/firebase-demo-linux-x86_64.tar.gz) |
| Linux arm64 | [firebase-demo-linux-arm64.tar.gz](https://github.com/SuperNSH/firebase/releases/latest/download/firebase-demo-linux-arm64.tar.gz) |
| Windows x86_64 | [firebase-demo-windows-x86_64.zip](https://github.com/SuperNSH/firebase/releases/latest/download/firebase-demo-windows-x86_64.zip) |
| Windows arm64 | [firebase-demo-windows-arm64.zip](https://github.com/SuperNSH/firebase/releases/latest/download/firebase-demo-windows-arm64.zip) |
| iOS simulator | [firebase-demo-ios-simulator.zip](https://github.com/SuperNSH/firebase/releases/latest/download/firebase-demo-ios-simulator.zip) |
| Android (arm64) | [firebase-demo-android.apk](https://github.com/SuperNSH/firebase/releases/latest/download/firebase-demo-android.apk) |
| Web (static site) | [firebase-demo-web.tar.gz](https://github.com/SuperNSH/firebase/releases/latest/download/firebase-demo-web.tar.gz) |

- **macOS:** the app is signed ad hoc, not notarized. Clear the browser quarantine before opening it: `xattr -dr com.apple.quarantine <the unzipped .app>`.
- **iOS simulator:** an arm64 simulator build, so it needs Xcode with an iOS simulator runtime on an Apple silicon Mac. Unzip and install it on a booted simulator with `xcrun simctl install booted <the unzipped .app>`.
- **Android:** installed against the demo-nsh emulator project; without the emulator the app still opens and the messaging screen shows the native tier's answer.

## Use it in Rust

```rust
use std::sync::Arc;
use nsh_firebase_auth::{Auth, MemoryStore};
use nsh_firebase_core::{FirebaseOptions, initialize_app};

let app = initialize_app(FirebaseOptions::demo(), "[DEFAULT]")?;
let auth = Auth::new(app, Arc::new(MemoryStore::new()));
let user = auth
    .sign_in_with_email_and_password("demo@demo-nsh.test", "fake-password-1")
    .await?;
println!("{}", user.uid);
```

Add `nsh-firebase-native` and call `nsh_firebase_native::install()` first to reach the SDK products; see [docs/setup.md](docs/setup.md).

## Use it in TSX

```tsx
import { mount, signal, Text, View } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { Auth } from "nsh-firebase/auth";

const auth = new Auth(initializeApp(demoOptions()));
const status = signal("signed out");

async function signIn() {
  try {
    const user = await auth.signInWithEmailAndPassword("demo@demo-nsh.test", "fake-password-1");
    status.set(`signed in as ${user.uid}`);
  } catch (error) {
    status.set(`failed: ${(error as { code?: string }).code ?? "unknown"}`);
  }
}

function App() {
  return (
    <View class="flex-1 gap-4 p-4">
      <Text>{status()}</Text>
      <Text role="button" onPress={signIn}>Sign in</Text>
    </View>
  );
}

mount(App);
```

`examples/demo` is the complete TSX app. `examples/tsx-app` holds the TSX test suite, and `examples/rust-app` holds the Rust app and headless tests.

## Limits

- Real phones, FCM and APNs delivery, App Check attestation, and events, traces and crash reports reaching a Firebase console have never been verified. CI has no real Firebase project; it uses the emulator suite, scripted servers and fake native modules.
- Messaging, Crashlytics, Performance and In-App Messaging have no SDK on Linux and Windows. On the web, Messaging, Performance and SDK Analytics need the page host.
- On macOS the SDKs cover Analytics, App Check, Crashlytics, Messaging and Installations, and only in a bundled app; App Check, Installations and Messaging also need a signed one.
- App Distribution is iOS only and Phone Number Verification Android only.
- On Android no message handler runs while the app's process is dead; messages wait for the next start.

The full list, with reasons, is in [docs/STATUS.md](docs/STATUS.md).

## Sandbox

Nothing in this repository talks to a real Firebase project. The emulator suite uses the `demo-nsh` project with fake fixtures in `fixtures/`:

```sh
bun install
bun run test:emulator
```

The suite starts Auth on 19099, Realtime Database on 19000, Storage on 19199, Firestore on 18080, Functions on 15001 and the hub on 14400. Analytics and monitor sandbox tests also need the local collector (`bun tools/collector/server.ts`, port 18742). No account, credentials or billing.

## Layout

- `crates/`: 20 Rust crates. The 13 of 0.2.0, plus `nsh-firebase-ai`, `-data-connect`, `-in-app-messaging`, `-app-distribution`, `-phone-number-verification`, `-native` and `-cli`.
- `tsx/`: the TSX package. `tsx/nsh.json` is its nshm manifest; the root `nsh.json` is the repository's export map, kept identical.
- `contract/`: the wire contract, its generator, the test vectors both languages read, and the parity name lists.
- `native/ios/NshFirebase`, `native/android`: the Swift and Java sides of the native module, and the handlers the embedding hosts use.
- `web/`: the page host and its test.
- `examples/demo`: the user-facing TSX demo, packaged for nine targets. `examples/rust-app`: the Rust demo. `examples/tsx-app`: the TSX test suite. `examples/native-app`: the packaged app CI launches on each target to probe every native call. `examples/host-ios`, `examples/host-android`: embedding hosts.
- `scripts/`: CI gates, the Apple and Android native builds (`scripts/native`) and the launch checks (`scripts/launch`).
- `emulator/`, `fixtures/`, `tools/collector`: the sandbox.

## What CI does

Nothing builds on a developer's machine. GitHub Actions compiles, tests and packages everything; read the results with `gh run`.

- **Fast**, on every branch push: format, Clippy and tests on Linux including `examples/rust-app`, wasm, the TSX package and `examples/tsx-app`, `nsh check` of the demo, the contract drift check, the parity check, and the emulator suite.
- **native**: the native module's tests, and `examples/native-app` packaged and launched on the iOS simulator, an Android emulator, macOS, Linux, Windows and the web, with and without the SDKs.
- **Native unit tests**: the Swift and Java tests.
- **CI**, on `master` and pull requests: all of Fast, Rust on macOS and Windows, package checks, cross-checks, launches on the nine targets, the demo release and the embedding hosts.

[docs/STATUS.md](docs/STATUS.md) lists the last passing runs and what they did not cover.

## Documentation

- [docs/setup.md](docs/setup.md), [setup-ios.md](docs/setup-ios.md), [setup-android.md](docs/setup-android.md), [web.md](docs/web.md): installing and setting up.
- [docs/parity.md](docs/parity.md): which code answers each product on each platform.
- [docs/status/](docs/status): one page per product, with its behavior, limits and the React Native Firebase names it covers.
- [docs/STATUS.md](docs/STATUS.md): what CI runs and what is unverified.
- [docs/wire.md](docs/wire.md): the wire contract, generated from `contract/wire.json`.
- [docs/migration-0.2.md](docs/migration-0.2.md), [docs/migration-rnfirebase.md](docs/migration-rnfirebase.md): moving from 0.2.0 or from React Native Firebase.

## License

MIT, as in [LICENSE](LICENSE).
