# Crashlytics

The TSX client is `tsx/crashlytics` and the Rust client is
`crates/nsh-firebase-crashlytics`. Crashlytics has no public REST API, so every
call needs the Firebase SDK and rejects `core/unavailable` without it.

## Errors

`recordError` takes an `Error`, any other value, or `{ code, message, stack,
frames }`, and reads the frames out of V8, QuickJS and JavaScriptCore stacks.
`captureErrors(work)` records what `work` throws and throws it again.

`CrashlyticsBoundary` (TSX) and `crash_boundary` (Rust) show a fallback and
record the error. `install_panic_hook` (Rust) records each panic as fatal with
its place and backtrace, then runs the hook that was there before. It sends the
report from the engine's thread, so a panic that ends the process straight away
may not be recorded by it.

## Parity

| API | Decision | Note |
| --- | --- | --- |
| `getCrashlytics`, `SDK_VERSION` | done | |
| `log`, `setUserId`, `setAttribute`, `setAttributes` | done | |
| `recordError` | done | Takes a name, fatal, reason and information. |
| `crash` | done | |
| `checkForUnsentReports`, `sendUnsentReports`, `deleteUnsentReports` | done | |
| `didCrashOnPreviousExecution` | done | |
| `setCrashlyticsCollectionEnabled` | done | `isCrashlyticsCollectionEnabled` reads it. |

## Tests

- `examples/tsx-app/tests/contract/crashlytics.test.tsx` and
  `crates/nsh-firebase-crashlytics/tests/wire.rs` check every call against its
  vector.
- `examples/tsx-app/tests/crashlytics.test.tsx` checks frames, capture and the
  boundary. `crates/nsh-firebase-crashlytics/tests/panic_ui.rs` checks the panic
  hook and the boundary.

Not verified: a report in a real Firebase console, which needs a real project.
