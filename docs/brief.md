# Brief

Firebase for Native Shell apps, with the same product shape in Rust and TSX. A product works in two places:

- The pure tier: Rust crates and the TSX package call NSH's `fetch` and WebSocket directly. It runs on every NSH target and is what `nsh package` ships for desktop and web.
- The native tier: the iOS SwiftPM package and the Android Gradle module wrap the platform Firebase SDKs. The example hosts register them as `firebase.*` handlers for FCM, native Analytics, and automatic Performance capture.

The repository is a virtual Cargo workspace of 13 crates. The TSX package is in `tsx/`, the user demo in `examples/demo`, the TSX test app in `examples/tsx-app`, and the Rust app in `examples/rust-app`. `examples/host-ios`, `examples/host-android`, `native/`, `emulator/`, `fixtures/`, and `tools/collector` are specific to this repository's native and sandbox work.

No real Firebase project is used. The emulator suite runs project `demo-nsh` with fixtures, and the native hosts read the same fake files.

See `goals.md` for the acceptance criteria, `parity.md` for the per-product table, and `decisions.md` for the choices that shape the layout.
