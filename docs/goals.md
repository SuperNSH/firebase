# Goals

What this repository promises, and what CI checks:

- **One API shape in Rust and TSX.** Every product has the same names, stable codes and behavior in both languages. A test exists in both.
- **Honest tiers.** The pure tier implements what it can over REST and WebSocket. The native tier implements what needs the SDK. A native-only operation fails with `core/unavailable` in the pure tier.
- **Every target.** The crates compile for iOS, the iOS simulator, Android and wasm. The demo packages for macOS (x86_64 and arm64), Linux (x86_64 and arm64), Windows (x86_64 and arm64), the iOS simulator, Android arm64, and the web.
- **A sandbox, never a real project.** Auth, Database, Storage, Firestore and Functions use the emulator suite; Analytics and the monitor use the local collector; the native hosts use `fixtures/`.
- **Format, lint, test, package.** CI runs `cargo fmt`, Clippy with `-D warnings`, the workspace tests, the Rust example, the TSX package gates, `publish-crates.sh verify`, `check-nsh-add.sh`, the cross-checks, the emulator suite and a clean-clone proof.
- **A release train.** A changelog entry bumps the 13 crates, tags the release, publishes to crates.io, replaces the nine demo artifacts, and deploys the web demo to Pages.
