# Parity inventory: Remote Config, Installations, App Check, Functions, Firebase AI

Read-only. No build, test, emulator or live service was run. Everything comes from source unless marked UNVERIFIED.
Ours: this repository at 73c7b44 (chore/nsh-0.9). References: RNFB 27.1.0 and FlutterFire (firebase_ai 5.1.0, remote_config 7.0.1) in refs; firebase-ios-sdk 13.1.1; NSH v0.9.0 tag in the nsh checkout.

Short paths: RC-ts = tsx/remote-config/client.ts, RC-rs = crates/nsh-firebase-remote-config/src/client.rs, FIS-ts = tsx/installations/index.ts, FIS-rs = crates/nsh-firebase-installations/src/installations.rs, AC-ts = tsx/app-check/index.ts, AC-rs = crates/nsh-firebase-app-check/src/app_check.rs, FN-ts = tsx/functions/functions.ts, FN-rs = crates/nsh-firebase-functions/src/functions.rs, Swift = native/ios/NshFirebase/Sources/NshFirebase/NshFirebase.swift, Java = native/android/src/main/java/dev/nsh/firebase/NshFirebase.java.

Status: ok / partial / missing / broken. Targets: A Android, I iOS, M macOS, W Windows, L Linux, web. "Path" is the decision: REST = pure client code on every target; SDK = platform SDK; both = REST everywhere, SDK used where it adds something.

## 1. Conclusions

1. Remote Config works nowhere in the pure tier. "Needs OAuth" (RC-ts:23-27, RC-rs:155-162) is wrong: only the admin template API needs OAuth. Client SDKs call firebaseremoteconfig.googleapis.com/v1/projects/{id}/namespaces/firebase:fetch with the API key, a FID and a FIS token, all of which we can already produce.
2. Functions defaults to 127.0.0.1:15001 (tsx/functions/wire.ts:37-40, crates/nsh-firebase-functions/src/wire.rs:35-41), so an unconfigured app never reaches production.
3. App Check never protects anything. Only debug exchange exists, and no product sends X-Firebase-AppCheck (zero grep hits).
4. Firebase AI / Vertex AI is absent in both tiers. All of it is REST, SSE and WebSocket; no native SDK is needed.
5. Rust on web: Clock, FID and debug code call std::time::SystemTime::now(), which panics on wasm32-unknown-unknown. Use nsh_core::time::unix_ms().
6. The native tier is reached only where an embedding app registers the handlers (examples/host-*). host.available() is false in standalone nsh-packaged apps, so those run pure code even on iOS and Android (tsx/core/tier.ts:59-61). Native-only features need #[native_module] Rust crates with package.metadata.nsh linker args / AARs.
7. Windows, Linux and web run pure code and do not crash in TSX. Risk: any host that is available but has no firebase handlers selects NativeTier and every call fails core/host-error with no fallback.

## 2. Remote Config

| API (RNFB / FlutterFire) | TSX | Rust | iOS | Android | Status | Path | Priority | Evidence |
|---|---|---|---|---|---|---|---|---|
| getRemoteConfig(app) / instanceFor | new instance per call, loses state | constructors only, no selector | default app | default app | partial | REST | core | RC-ts:212; RC-rs:84,210 |
| getRemoteConfig options templateId, initialFetchResponse | no | no | no | no | missing | REST | niche | RNFB modular |
| fetchConfig / fetch | no | no | no | no | missing | both | core | RC-ts:80-152 |
| fetch(expirationSeconds) (namespaced RNFB) | no | no | no | no | missing | both | niche | |
| activate | no | no | no | no | missing | both | core | |
| fetchAndActivate | throws remote-config/unavailable unless an admin-template transport is passed; conditions not evaluated | same | always true on success | real changed flag | broken | both | core | RC-ts:125-127; Swift:531 |
| ensureInitialized | no | no | no | no | missing | both | core | |
| settings / setConfigSettings (minimumFetchIntervalMillis 43200000, fetchTimeoutMillis 60000) | no | no | no | no | missing | both | core | |
| throttling and backoff (429/503) | no | no | SDK | SDK | missing | both | core | types.ts:3 lacks throttled |
| setDefaults / defaultConfig | yes | yes | booleans become 1/0 | drops nulls | partial | both | core | Swift:508-516 |
| getDefaults (ours) | yes | yes | scalars null | omits overridden keys, coerces strings | broken | both | secondary | Swift:518-523; Java:479-487,568-580 |
| setDefaultsFromResource | no | no | no | no | missing | SDK or asset JSON | niche | |
| getAll | no | no | no | no | missing | both | core | |
| getValue with getSource (static/default/remote) | get returns string | same | string | string | partial | both | core | native get{key} replies only value |
| getString / getBoolean / getNumber (getInt/getDouble) | yes | yes | yes | yes | ok | both | core | Rust get("") None vs TSX throw: RC-rs:116, RC-ts:105 |
| fetchTimeMillis / lastFetchTime | pure only | pure only | not in reply | not in reply | partial | both | secondary | RC-ts:154-210 |
| lastFetchStatus | yes | yes | no-fetch-yet/unknown | no-fetch-yet | broken | both | secondary | Swift:551-552; Java:565 vs no_fetch_yet |
| onConfigUpdate / onConfigUpdated | no | no | no | no | missing | both | core | REST stream firebaseremoteconfigrealtime |
| update error codes (stream-error, not-fetched, message-invalid, unavailable) | no | no | no | no | missing | both | secondary | |
| setCustomSignals | no | no | no | no | missing | both | secondary | body custom_signals |
| reset (Android RNFB) | no | no | no | no | missing | both | niche | |
| setLogLevel / isSupported | no | no | no | no | missing | REST | niche | |
| persistence of fetched and active config | no | no | SDK | SDK | missing | both | core | |
| error codes throttled, fetch-failed, forbidden, server error | collapse to core/host-error natively | same | message only | message only | missing | both | core | |
| analytics-audience conditions, personalization, A/B | no | no | SDK | SDK | partial | SDK | secondary | REST fetch accepts analytics_user_properties; audience needs Analytics SDK (UNVERIFIED service side) |

Pure wire (read from iOS SDK): POST v1/projects/{id}/namespaces/firebase:fetch?key=; body app_id, app_instance_id, app_instance_id_token, language_code, country_code, platform_version, time_zone, sdk_version, package_name, custom signals; headers x-goog-firebase-installations-auth, if-none-match; reply entries/state/etag. Realtime: POST firebaseremoteconfigrealtime.googleapis.com/v1/projects/{number}/namespaces/firebase:streamFetchInvalidations; number is field 2 of appId. Browser CORS for the realtime host UNVERIFIED (the web SDK does use it). Rust needs a streaming transport, since nsh_core fetch returns whole bodies.

## 3. Installations

| API | TSX | Rust | iOS | Android | Status | Path | Priority | Evidence |
|---|---|---|---|---|---|---|---|---|
| getInstallations(app) / instanceFor | cached | yes | default app | default app | partial | REST | secondary | FIS-ts |
| getId | yes | yes | yes | yes | ok | both | core | FIS-ts:85; FIS-rs:112 |
| getToken(forceRefresh) | dropped on native | dropped on native | not read | false fixed | broken (native) | both | core | FIS-ts:95-96; FIS-rs:123-124; Swift:239-246; Java:301 |
| deleteInstallations / delete | no | no | no | no | missing | both | core | REST DELETE /installations/{fid} |
| onIdChange | no | no | no | no | missing | both | secondary | iOS InstallationIDDidChange, Android registerFidListener |
| concurrent callers share one registration | throws register-in-progress | RegisterGuard error | SDK | SDK | broken | REST | core | FIS-ts:146-151; FIS-rs:23-32 |
| 401/404 re-registration, 5xx retry | no | no | SDK | SDK | missing | REST | secondary | |
| FID randomness | JS | RandomState hash; not cryptographic | SDK | SDK | partial | REST | secondary | fid.rs:20-28; on wasm RandomState has no OS entropy (UNVERIFIED) |

## 4. App Check

| API | TSX | Rust | iOS | Android | Status | Path | Priority | Evidence |
|---|---|---|---|---|---|---|---|---|
| initializeAppCheck / activate(provider, autoRefresh) | no | no | no | no | missing | both | core | AC-ts:96 |
| getToken(forceRefresh) | {debug} only, no force | debug only | debug factory set after configure | debug only | broken | both | core | AC-ts:46; AC-rs:95; Swift:597-609; Java:536-546 |
| getTokenResult with expirationTime | pure only | pure only | token only | token only | partial | both | secondary | |
| getLimitedUseToken | no | no | no | no | missing | both | core | REST limited_use flag |
| onTokenChanged / onTokenChange | no | no | no | no | missing | both | core | |
| setTokenAutoRefreshEnabled | no | no | no | no | missing | both | core | |
| Apple App Attest | no | no | no | - | missing | SDK | core | iOS 14, macOS 11.3 per SDK header |
| Apple DeviceCheck | no | no | no | - | missing | SDK | core | |
| App Attest with DeviceCheck fallback | no | no | no | - | missing | SDK | core | |
| Android Play Integrity | no | no | - | no | missing | SDK | core | native/android/build.gradle has no playintegrity artifact |
| Android / iOS reCAPTCHA (FlutterFire) | no | no | no | no | missing | SDK | niche | not on macOS |
| Web reCAPTCHA v3 / Enterprise | no | no | - | - | missing | page JS host module + REST exchange | core (web) | exchangeRecaptchaV3Token / exchangeRecaptchaEnterpriseToken |
| CustomProvider | no | no | no | no | missing | REST | core | only option besides debug on W and L |
| Debug provider + token argument | yes | yes | no token passthrough | no token passthrough | partial | both | core | |
| Windows debug provider (FlutterFire) | yes | yes | - | - | ok | REST | secondary | same REST exchange |
| X-Firebase-AppCheck on Auth, Firestore, RTDB, Storage, Functions, AI | no | no | SDK | SDK | missing | REST | core | no hits in tsx/ or crates/ |
| refresh before expiry, single in-flight request | no | no | SDK | SDK | missing | REST | core | AC-ts:66 uses cache to exact expiry |
| cache keyed by app id and debug token | app name only | same | - | - | broken | REST | secondary | store.rs store_key |
| codes provider-not-ready, token-error, token-null | no | no | no | no | missing | both | secondary | |

## 5. Functions

| API | TSX | Rust | iOS | Android | Status | Path | Priority | Evidence |
|---|---|---|---|---|---|---|---|---|
| getFunctions(app) | yes, default = emulator | same | default app | default app | broken | REST | core | wire.ts:37-40; wire.rs:35-41 |
| getFunctions(app, region) | pure only | pure only | no | no | broken (native) | REST | core | FN-ts:58-68; Swift:611-623; Java:548-559 |
| custom domain | no | no | no | no | missing | REST | secondary | |
| connectFunctionsEmulator / useFunctionsEmulator | pure only | pure only | no | no | partial | REST | core | no localhost to 10.0.2.2 remap |
| httpsCallable -> {data} | returns raw | returns raw | yes | yes | partial | REST | core | FN-ts |
| options.timeout (70 s / 60 s) | none | none | NSH 30 s | NSH 30 s | missing | REST | core | tier.ts:14-20 |
| options.limitedUseAppCheckTokens | no | no | no | no | missing | REST | secondary | |
| abort signal | no | no | no | no | missing | REST | secondary | |
| httpsCallableFromUrl / FromUri | no | no | no | no | missing | REST | secondary | |
| callable.stream | no | no | no | no | missing | REST | core | SSE message/result/error frames |
| HttpsError code/message/details | pure yes | pure yes | message only | message only | broken (native) | REST | core | Swift:611-623 |
| unsupported-type, failed-to-parse-wrapped-number, int64 @type wrapper | no | no | SDK | SDK | missing | REST | niche | |
| Auth header | sync withAuth only | same | SDK auth not linked | SDK | partial | REST | core | not wired to our Auth |
| App Check and Firebase-Instance-ID-Token headers | no | no | SDK | SDK | missing | REST | core / secondary | |
| allowInsecureTokenAttachment (FlutterFire) | no | no | - | - | missing | REST | niche | |

Decision: make Functions pure on every target. The native handler adds no capability and loses region, emulator, our Auth session and codes.

## 6. Firebase AI / Vertex AI

Nothing exists: no tsx/ai, no crate, no export in nsh.json or tsx/nsh.json, no handler. Every row: missing, REST/WebSocket, pureFeasible on A I M W L web.

| API | Priority | Notes |
|---|---|---|
| getAI(app,{backend, useLimitedUseAppCheckTokens, appCheck, auth}); FlutterFire FirebaseAI.googleAI()/vertexAI()/agentPlatform | core | App Check / Auth tokens optional |
| GoogleAIBackend, AgentPlatformBackend(location=global), VertexAIBackend, BackendType | core | paths below |
| getGenerativeModel(model, generationConfig, safetySettings, tools, toolConfig, systemInstruction, requestOptions) | core | |
| generateContent | core | :generateContent |
| generateContentStream | core | :streamGenerateContent?alt=sse; Rust needs stream transport |
| countTokens | core | Google AI wraps in generateContentRequest |
| startChat, ChatSession sendMessage/sendMessageStream/getHistory | core | history serialised through one queue |
| automatic function calling (functionReference / AutoFunctionDeclaration, max 10) | secondary | |
| tools: functionDeclarations, googleSearch, googleMaps, codeExecution, urlContext | secondary | JSON only |
| Schema builder, JSONSchema, responseSchema, responseJsonSchema | core | |
| GenerationConfig incl. thinkingConfig, imageConfig, responseModalities, mediaResolution, speechConfig | secondary | |
| SafetySetting / Harm enums, FinishReason, BlockReason, Grounding, Citation, UsageMetadata, UrlContextMetadata | core | types; GoogleAI mappers required |
| response helpers text, inlineDataParts, functionCalls, thoughtSummary | core | |
| Part types inlineData, fileData, functionCall, functionResponse, executableCode, codeExecutionResult | core | |
| RequestOptions timeout 180 s, baseUrl, signal | core | |
| AIError + AIErrorCode; FlutterFire typed exceptions | core | |
| getTemplateGenerativeModel generateContent/Stream/startChat | secondary | /templates/{id}:templateGenerateContent, templateStreamGenerateContent |
| getLiveGenerativeModel, connect, LiveSession send*/receive/resumeSession/close | secondary | WebSocket; browser refuses custom headers; audio capture/playback is app territory |
| RealtimeInputConfig, transcription, session resumption, context compression, start/stopActivityRealtime | secondary | |
| InferenceMode / on-device hybrid | niche | enum only in RNFB; needs Gemini Nano / Chrome |
| Imagen | niche | removed from public exports of both references; do not build |
| @rnfirebase/vertexai getVertexAI, VertexAIError, VertexAIModel | niche | deprecated alias over AI, default us-central1 |
| restricted-key headers X-Android-Package/Cert, x-ios-bundle-identifier | secondary | values need native code; also needed by every REST product |

Wire: https://firebasevertexai.googleapis.com/v1beta/projects/{p}/models/{m}:task (Google AI) or /projects/{p}/locations/{l}/publishers/google/models/{m}:task. Headers x-goog-api-key, x-goog-api-client, X-Firebase-Appid, X-Firebase-AppCheck, Authorization: Firebase {idToken}. Live: wss://firebasevertexai.googleapis.com/ws/google.firebase.vertexai.v1beta.GenerativeService/BidiGenerateContent?key= or LlmBidiService/BidiGenerateContent/locations/{l}; send setup, wait for setupComplete.
NSH 0.9: TSX has streaming fetch, AbortController, TextDecoder and WebSocket on all targets. Rust has no streaming fetch in nsh_core and only a WebSocketTransport trait; whether an app can open a socket from Rust is UNVERIFIED.

## 7. Host-call trace

| Call | TSX/Rust sends | iOS reads -> replies | Android reads -> replies | Verdict |
|---|---|---|---|---|
| firebase.remote-config.setDefaults | {map} | map -> {} | map -> true | reply ignored; bool bridging bug on iOS |
| firebase.remote-config.getDefaults | {} | -> {map} of jsonValue | -> {map} of DEFAULT-source keys | broken on both |
| firebase.remote-config.fetchAndActivate | {} | -> {activated,lastFetchStatus} | same shape | activated and status wrong |
| firebase.remote-config.get | {key} | -> {value} | -> {value} | ok |
| firebase.installations.getId | {} | -> {id} | -> {id} | ok |
| firebase.installations.getToken | {} (force dropped) | -> {token} | -> {token} | force lost at both ends |
| firebase.appCheck.getToken | {debug} | -> {token} | -> {token} | no expiry; non-debug cannot succeed |
| firebase.functions.call | {name,data} | -> {result} | -> {result} | region, emulator, timeout, code, details lost |

Every native failure is NshHostReply.reject(String): no code, so it becomes core/host-error. Use a resolved envelope {error:{code,message,details}}. host.call uses the 30 s default; RC fetch and callables may take 60-70 s.

## 8. Bugs

Listed in the structured result. Confirmed known bugs: iOS setConsent wants Bool (Swift:349-361); setUserProperty sends key (tsx/analytics/client.ts:122, crates/nsh-firebase-analytics/src/client.rs:252) and both natives read name (Swift:161-167, Java:221); iOS logScreenView reads name/class (Swift:168-173) while TSX sends screenName/screenClass, Android is right; Android requestPermission has no Activity (Java:772-783); HTTP metrics start and stop after the request (Swift:386-387, Java:331-347); Android App Check debug only (Java:536-546); setDebugViewEnabled has no handler (Swift:25-61); no non-test HostChannel (all impls are under tests). nsh_core v0.9.0 exposes host_call, host_call_with, host_post, on_host_event, so a real one is feasible; our HostCallFuture requires Send and theirs may not be (UNVERIFIED).

## 9. Platform safety

- macOS: Package.swift declares iOS 15 only; the SDK supports macOS 11 for RC, FIS, App Check and Functions.
- Windows/Linux: RC, FIS, Functions and AI fully pure. App Check debug + custom only; attestation calls must fail app-check/needs-attestation.
- Web TSX: CORS applies. Web Rust: the SystemTime panic above.
- iOS: an unconfigured default app makes SDK accessors raise NSException or fatalError: guard every dispatch, not just messaging.token.
- capabilities.network must list firebaseremoteconfig, firebaseremoteconfigrealtime, firebaseinstallations, firebaseappcheck and firebasevertexai.googleapis.com plus *.cloudfunctions.net and *.run.app.

## 10. Build order

1. Core: error envelope, timeout option, abort, multi-app options (messagingSenderId etc.), header provider for App Check/Auth, Rust streaming transport and clock fix.
2. Installations fixes, then RC REST client + realtime.
3. App Check provider model (custom, debug, web reCAPTCHA; native providers through a native module).
4. Functions default, stream, fromUrl, timeout.
5. AI: types, REST, SSE, chat, templates, Live.
