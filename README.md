# nsh-firebase

Firebase for [Native Shell](https://nsh.dev) apps, in Rust and in TSX. The products share one API shape across two tiers:

- **Pure tier** — the `nsh-firebase-*` crates and the `nsh-firebase` TSX package over NSH's `fetch` and WebSocket: Auth over Identity Toolkit, Realtime Database over REST with SSE listeners, Storage with resumable uploads, Analytics as a batching queue, Performance traces, and a network monitor. Works on every target, including `nsh package` apps on desktop and web.
- **Native tier** — `native/ios/NshFirebase` (SwiftPM over the Firebase Apple SDK) and `native/android` (Gradle module over the Firebase BoM), registered as `firebase.*` handlers by the hosts in `examples/host-ios` and `examples/host-android`. This tier supplies FCM tokens and messages, the native Analytics pipeline, and automatic Performance capture.

Products: Auth, Realtime Database, Cloud Storage, Cloud Messaging, Analytics, Performance, Firestore, Remote Config, Crashlytics, Installations, App Check, and Cloud Functions (callable).

`docs/parity.md` records what each tier supports; `docs/decisions.md` records why. Status and evidence live in [docs/STATUS.md](docs/STATUS.md).

## Install

Rust apps add the products they use:

```sh
cargo add nsh-firebase-core nsh-firebase-auth nsh-firebase-database
```

TSX apps install the package:

```sh
nsh add nsh-firebase
```

Needs NSH 0.8.1 or later. The TSX package is not on npm yet: until it is published, add a path dependency to this checkout's `tsx/` directory in the app's `nsh.json`:

```json
{
  "dependencies": {
    "nsh-firebase": { "path": "path/to/firebase/tsx" }
  }
}
```

The TSX imports are `nsh-firebase` and the subpaths `nsh-firebase/core`, `/auth`, `/database`, `/storage`, `/messaging`, `/analytics`, `/perf`, `/monitor`, `/firestore`, `/remote-config`, `/crashlytics`, `/installations`, `/app-check`, and `/functions`.

## Try the demo

The demo in `examples/demo` has a screen per product. Open it on the web at https://supernsh.github.io/nsh-firebase/, or download a build of the latest `master`:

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

The crates cover the pure tier. The native tier is reached through the same `nsh-core` host channel; see [docs/setup.md](docs/setup.md).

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

## Platform support

The pure tier runs wherever NSH runs: macOS, iOS, Linux, Android, Windows, and the web. The native tier is wired only in the two example hosts and needs the platform's Firebase SDK. Items that are native-only fail with a stable `core/unavailable` code in the pure tier instead of pretending to work; `docs/parity.md` has the table.

## Sandbox

Nothing in this repository talks to a real Firebase project. The emulator suite uses the `demo-nsh` project with fake fixtures in `fixtures/`:

```sh
bun install
bun run test:emulator
```

The suite starts auth on 19099, database on 19000, storage on 19199, Firestore on 18080 and the hub on 14400. Analytics and monitor sandbox tests also need the local collector (`bun tools/collector/server.ts`, port 18742). No account, credentials, or billing.

Other scripts: `bun run gate:rust`, `bun run test:packages`, `bun run test:demo`, `bun run emulator:start`, `bun run check:evidence`, and `bun run check:nsh-add`.

## Layout

- `crates/`: the 13 published Rust crates.
- `tsx/`: the TSX package. `tsx/nsh.json` is its TSX-only nshm manifest; the root `nsh.json` is the repository's export map.
- `tests/`: Rust integration tests live with each crate; the TSX suite is in `examples/tsx-app/tests`.
- `examples/demo/`: the user-facing TSX demo packaged for the nine release targets.
- `examples/tsx-app/`: the TSX test app and `nsh test` suite.
- `examples/rust-app/`: the Rust app and headless test.
- `examples/host-ios`, `examples/host-android`: the native hosts, kept for the native tier.
- `native/`, `emulator/`, `fixtures/`, `tools/collector`: the platform SDK wrappers and the sandbox.
- `docs/`: `brief.md`, `goals.md`, `decisions.md`, `parity.md`, plus the status and evidence records.

## What CI does

- **Format** and **Rust** on Linux, macOS and Windows: `cargo fmt`, Clippy with `-D warnings`, and the workspace tests, plus `examples/rust-app`.
- **Package**: `scripts/publish-crates.sh verify` and `scripts/check-nsh-add.sh`, which adds `tsx/` to a fresh app with `nsh add --path`, checks every subpath, builds, and proves a misspelled import fails.
- **Cross-check** for iOS, the iOS simulator, Android and wasm.
- **TypeScript**: the package gates, `nsh check`/`nsh build`/`nsh test` in `examples/tsx-app`, and `nsh check` in `examples/demo`.
- **Demo**, on `master` only: all nine targets, then the `latest` release and Pages are replaced.
- **Emulator**, **clean-proof**, **host-ios**, **host-android**, and the demo tests are kept as repository-specific jobs.

The Rust example path-depends on a sibling `nsh-form` checkout at `../nsh-form` (from the repository's parent directory); CI clones it at the pinned commit.

Nothing builds on a developer's machine. Compile, test, and package in CI, and read the results with `gh run`.

## Documentation

- [docs/STATUS.md](docs/STATUS.md) — what is verified, how, and what is not.
- [docs/parity.md](docs/parity.md) — the per-product tier table.
- [docs/setup.md](docs/setup.md) — per-platform native setup.
- [docs/migration-rnfirebase.md](docs/migration-rnfirebase.md) — the React Native Firebase call map.
- [docs/research.md](docs/research.md) — the upstream study.
- [docs/status/](docs/status) and [docs/evidence/](docs/evidence) — per-area records and logs.

## License

MIT, as in [LICENSE](LICENSE).
