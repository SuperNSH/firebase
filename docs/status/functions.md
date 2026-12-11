# Cloud Functions

Functions is HTTP on every target, in Rust (`nsh-firebase-functions`) and TypeScript (`nsh-firebase/functions`). Both call the same wire format, share the vectors in `contract/engine-vectors/functions`, and fail with the same `functions/*` codes. The native tier is never used.

| Reference name | Status | Here |
|---|---|---|
| `getFunctions` | done | `getFunctions(app?, regionOrCustomDomain?)`; Rust `get_functions(&app, Option<&str>)` |
| `httpsCallable` | done | answers `{ data }`, with `.stream()`; Rust `functions.https_callable(name)` |
| `httpsCallableFromUrl` | done | Rust `functions.https_callable_from_url(url)` |
| `connectFunctionsEmulator` | done | Rust `functions.connect_emulator(host, port)`; loopback becomes 10.0.2.2 on Android |
| `FunctionsError`, `HttpsError` | done | one class with `code`, `message`, `details` |
| `HttpsErrorCode` | done | the values keep the `functions/` prefix; Rust has the constants |
| `SDK_VERSION` | done | Rust reads `nsh_firebase_core::SDK_VERSION` |

## Behavior

- **URL.** The emulator first, then the custom domain, then `https://{region}-{project}.cloudfunctions.net`. The emulator comes from `connectFunctionsEmulator`, from the app's options, or, for a `demo-` project only, from 127.0.0.1:15001. Version 0.2.0 used that emulator for every project.
- **Timeout.** 70 seconds unless `timeout` says otherwise, then `functions/deadline-exceeded`. For a stream it is the longest silence, so a long answer is not cut off.
- **Cancel.** TypeScript takes an `AbortSignal` in the options of a call or a stream, and leaving a `for await` loop ends the stream; both give `functions/cancelled`. In Rust, drop the future or the stream.
- **Streams.** `.stream()` gives the messages and the result. A second-generation function that does not stream answers with its result and no messages; a first-generation one refuses with `functions/invalid-argument`.
- **Tokens.** The app's ID token and App Check token go with each call, or a limited-use App Check token with `limitedUseAppCheckTokens`. `withAuth` replaces the ID token. `withMessagingToken` adds the FCM token header. Over plain HTTP, tokens go only to this machine; `allowInsecureTokenAttachment` lifts that, as on Google's Apple SDK.
- **64-bit integers.** A `bigint` (Rust: an integer JSON cannot hold exactly) is sent as `Int64Value` or `UInt64Value`. Those values are read back as a `number` when it is exact and a `bigint` when not. Other failures are `functions/unsupported-type` and `functions/failed-to-parse-wrapped-number`.
- **The 0.2.0 methods** `functions.call(name, data)` and `functions.httpsCallable(name)` still answer the bare data. Rust's `with_host` and the `NATIVE_CALL` constant are gone.

A request that gets no answer keeps its `core/*` code (`core/network`, `core/access-denied`).

## Not verified

- Production functions, real App Check replay protection and the FCM header: no real project is used.
- Streaming on the web, iOS and Android: the code compiles for them, and no test runs a stream there.
