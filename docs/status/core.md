# Core status

Core is `tsx/core` and `crates/nsh-firebase-core`. Both hold the same names, codes and behavior. The wire contract they share is `contract/wire.json`; `docs/wire.md` is its readable form.

## What works

| Area | TSX | Rust |
|---|---|---|
| Native module | `useNative(module)` | `set_default_host(host)` |
| Is a call answered natively | `isNativeSupported(name)` | `is_native_supported(name)` |
| Call with a pure fallback | `nativeCallOr(name, args, pure)` | `call_or::<Call, _>(&args, pure)` |
| Native events | `nativeOn(event, listener)` | `default_host().on(event, listener)` |
| Apps | `initializeApp` (`initialize_app_with` in Rust takes a config), `getApp`, `getApps`, `deleteApp`, `app.onDelete` | the same in snake case |
| Tokens | `app.setAuthTokenProvider`, `app.setAppCheckTokenProvider`, `app.authToken`, `app.appCheckToken`, `app.onAuthTokenChanged` | the same in snake case |
| Request headers | `app.requestHeaders` | `app.request_headers` |
| Endpoints and emulators | `app.serviceUrl`, `app.connectEmulator` | `app.service_url`, `app.connect_emulator` |
| Requests | `requestText(url, { timeoutMs, signal })` | `send`, `send_within` |
| Streams | NSH's `fetch` and `WebSocket` | `stream::PlatformTransport`, and `stream::ScriptedTransport` for tests |
| Logging | `setLogLevel`, `onLog` | `set_log_level`, `on_log` |

A call goes to the native module if the module lists its product, else to the embedding host, else it fails with `core/unavailable`. The host is asked once for `firebase.core.capabilities`, with a limit of one second. A host that rejects that name is a 0.2.0 host and still gets every call. A host that never answers gets none. A native module with products is configured as soon as there is an app and a module, before its first call. A module that does not answer is given 30 seconds; after that its calls go ahead unconfigured and an error is logged.

Options accept `databaseURL` and `authURL`; a config that says `databaseUrl` or `authUrl` still loads in TSX and Rust. Production services need no URL in the options. On Android `connectEmulator` turns a loopback host into `10.0.2.2` unless `emulator.keepLoopback` is set; the app's nsh.json must then grant `10.0.2.2`. Hosts written in `options.emulator` are used as they are.

A request ends with `core/timeout` after ten minutes unless it says otherwise, and a token provider after 30 seconds. The first `requestHeaders` in an embedding host waits up to one second for the host's capabilities, because a key restricted to the app fails without them.

Errors, log entries and the Rust `Debug` output hold no API key, token or URL query.

## Parity with React Native Firebase

| Name | State | Note |
|---|---|---|
| `initializeApp`, `getApp`, `getApps`, `deleteApp` | done | |
| `SDK_VERSION`, `setLogLevel`, `onLog` | done | |
| `FilePath` | done | Only `DOCUMENT_DIRECTORY`, the app's data directory. In Rust, `data_dir` and `cache_dir`. |
| `getUtils` | excluded | No utils object: `isRunningInTestLab`, `playServicesAvailability` and `makePlayServicesAvailable` are functions of the package. |
| `registerVersion` | excluded | React Native Firebase throws here too: the call exists for the web SDK. |
| `metaGetAll`, `jsonGetAll` | excluded | They read React Native's Info.plist, AndroidManifest and firebase.json values, which no NSH product reads at run time. |
| `preferencesGetAll`, `preferencesSetBool`, `preferencesSetString`, `preferencesClearAll` | excluded | React Native Firebase's own preference store. Use NSH's `Storage`. |
| `setReactNativeAsyncStorage` | excluded | React Native only. |

## Limits

- A Rust app that runs with no host and does not grant `firebase.*` in `capabilities.host` gets `core/access-denied` from a native call where TSX gives `core/unavailable`. NSH checks the grant first and gives Rust no way to ask whether there is a host.
- In Rust, `app.connect_emulator` changes `app.service_url`, not the public `app.options`. A product follows it once it reads its endpoint from `app.service_url`.
- A Rust `FirebaseError` keeps only `nativeCode` of a failure's details; a new public field would break 0.2.0 struct literals.
- The wasm stream is compiled, not run.
- The stream module is tested against local servers without TLS. TLS on a device is unverified.
- No native module is tested here; the tests use a fake one.

## Adding a product to the contract tests

1. Add `examples/tsx-app/tests/contract/<product>-app.tsx` and `<product>.test.tsx`, as `core` has.
2. Add `crates/nsh-firebase-<product>/tests/wire.rs`.
3. Delete `contract/pending/<product>`.
4. After a change to `contract/wire.json` or a vector, run `node contract/generate.ts` and commit what it writes.
