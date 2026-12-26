# Decisions

### The workspace root is virtual

The repository publishes 13 crates, not one crate that re-exports the rest. The root `Cargo.toml` is a workspace manifest with no `[package]`; `examples/` is excluded so the demo apps have their own workspaces. This keeps each crate's dependencies and version independent.

### The TSX package is a TSX-only nshm in `tsx/`

`nsh add` reads a path whose root has a `Cargo.toml` as an NSH module and requires a `#[native_module]` at the crate root. This workspace has no root package and the crates are plain libraries without Rust-to-TSX bridges, so the repository root cannot also be the TSX package. `tsx/nsh.json` is the TSX-only manifest; the root `nsh.json` stays the repository export map. `scripts/check-nsh-add.sh` fails if the two export maps differ. This is a deliberate deviation from the single-root-manifest layout.

### 13 crates, no facade crate

A facade would add a 14th package that only re-exports others, with its own version and publish order, for no API gain. Apps add the products they use.

### NSH 0.11.1 is the pin

`nsh.json`, the crates, the Rust example and CI all pin 0.11.1. The TSX example and demo use it through the path dependency until the package is published. The pin moved from 0.9.0 to 0.10.0 on 2026-12-18, and to 0.10.1 on 2026-12-18.

### The browser sign-in session lives in `nsh-firebase-native`

`nsh-oauth2` 0.3.0 requires `nsh-core ^0.9`, and there is no release for NSH 0.10 or 0.11. An app that linked it got two copies of `nsh-core`, and the older one's runtime never starts, so opening a sign-in session panicked and `nsh package` refused the app. `crates/nsh-firebase-native/src/oauth` is a modified copy of its session code on this repository's NSH version. Go back to the crate once it has a release that follows NSH.

### Native hosts stay in the repository

The iOS and Android hosts are the only place the native tier is wired. They are kept as examples rather than moved out because the SwiftPM and Gradle modules, the fixture configs, and the hosts' handlers are one unit.

### The sandbox is the only backend

Every test and demo uses the emulator suite or the collector. There is no real project id, API key, or service account. The native hosts read the fake fixtures in `fixtures/`; token requests against them are meant to fail, and that failure is recorded as evidence.

### Demo packaging runs on `master`

The nine-target matrix is expensive. Pull requests run the format, Rust, package, cross-check, TypeScript, emulator, clean-proof, host and demo-test jobs; `nsh package` for all nine targets and the release/Pages replacement run on `master` (or a manual dispatch with `demo: true`).
