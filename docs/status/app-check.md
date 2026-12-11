# App Check status

`initializeAppCheck(app, { provider })` (Rust: `initialize_app_check(&app, &provider, auto_refresh)`) picks a provider. From then on `app.requestHeaders()` adds `X-Firebase-AppCheck` to what it returns, so every pure product that builds its requests with it sends the token. `activate` does the same and can be awaited.

## Providers

| Provider | Where the token comes from |
|---|---|
| `CustomProvider` | Your function, on every platform. It is told when the token is for limited use. |
| `DebugProvider` | The native SDK where the native module has App Check, else Google's debug token exchange. The debug token must be registered in the Firebase console. |
| `NativeProvider` (App Attest, DeviceCheck, App Attest with a DeviceCheck fallback, Play Integrity) | The native module. Without one it is `core/unavailable`: Linux, Windows, web, and any app that does not call `useNative`. |
| `ReCaptchaV3Provider`, `ReCaptchaEnterpriseProvider` | The page host's `firebase.auth.recaptcha` call and Google's exchange on the web, the native module on iOS and Android. Elsewhere `core/unavailable`. |
| `PlatformProvider` | One of the above for each platform. A platform it leaves out is `core/unavailable`. |

A provider that could not be activated is tried again by the next token request, so `useNative` may come after `initializeAppCheck`.

## Tokens

- Callers share one request in flight. A forced refresh never joins an ordinary one.
- Tokens from the pure providers are cached until they expire, in memory and in the app's storage under the project and app id. A store that fails or takes more than five seconds is ignored. Native tokens are cached by the SDK.
- With auto refresh on, the first token is asked for at once, and a token is renewed after half its life plus five minutes and at least five minutes before it expires. A token with ten minutes or less to live is renewed at half of that. A failed refresh waits 30 seconds, then twice as long each time, up to 16 minutes. No refresh waits longer than a day. Auto refresh follows `app.automaticDataCollectionEnabled` unless the option says otherwise.
- Limited-use tokens are asked for each time and never cached.
- A refused reCAPTCHA exchange holds the next one back: a day after a 403 or 404, else one second, doubling up to four hours. Until then a request fails with `app-check/throttled`.
- A provider, an exchange and a native call each end within 30 seconds.
- A new listener hears the token that is still valid. Listeners hear a new token once, and the failure of a request. In Rust one listener gets both as a `Result`.

A client made with `new AppCheck` or `getAppCheck(app, options)` and never activated works as in 0.2.0: `getToken({ debug: true })` exchanges `options.debugToken`, anything else needs a native host or fails with `app-check/needs-attestation`. It adds no header.

## Codes

| Code | When |
|---|---|
| `app-check/invalid-argument` | No provider, no site key, or an empty debug token |
| `app-check/invalid-debug-token` | The exchange refused the debug token (HTTP 400 to 403) |
| `app-check/exchange-failed` | Any other refusal of the exchange |
| `app-check/invalid-response` | An answer without a usable token |
| `app-check/token-error` | The custom provider, reCAPTCHA or the native SDK gave no token |
| `app-check/provider-not-ready` | A limited-use token before a provider was chosen |
| `app-check/throttled` | A reCAPTCHA exchange too soon after a refused one |
| `app-check/needs-attestation` | A token without a provider, native host or debug flag |
| `core/unavailable` | Attestation where there is none |

## Parity with React Native Firebase

| Name | State | Note |
|---|---|---|
| `initializeAppCheck`, `getToken`, `getLimitedUseToken` | done | Rust `get_token(debug)` keeps its 0.2.0 argument; `get_token_with` forces a refresh. |
| `onTokenChanged`, `setTokenAutoRefreshEnabled` | done | Also on iOS, where React Native Firebase has no token event. |
| `CustomProvider` | done | Also on iOS and Android. |
| `ReactNativeFirebaseAppCheckProvider` | done | Another name for `PlatformProvider`, which also takes `windows` and `linux`. In Rust only `PlatformProvider`. |
| `SDK_VERSION` | done | |

FlutterFire's `activate(providerWeb, providerAndroid, providerApple, providerWindows)` is a `PlatformProvider`, `getTokenResult` is `getToken`, and `onTokenChange` is `onTokenChanged`. FlutterFire's Windows provider also reads a debug token from the `APP_CHECK_DEBUG_TOKEN` environment variable; pass the token instead, because TSX has no environment variables.

## Tests

- TSX: `examples/tsx-app/tests/app-check.test.tsx`, `app-check-runtime.test.tsx` and `contract/app-check.test.tsx`.
- Rust: the crate's unit tests, `tests/app_check.rs`, `tests/app_check_ui.rs` (auto refresh on an engine with a manual clock), `tests/wire.rs` (the wire contract) and `tests/wasm.rs`.
- `contract/engine-vectors/app-check/schedule.json` holds the refresh, retry and throttle times of both languages.

Unverified: real App Attest, DeviceCheck, Play Integrity and reCAPTCHA tokens, and an exchange with Google. The tests use fake native modules and a stubbed network, because the emulator suite has no App Check.
