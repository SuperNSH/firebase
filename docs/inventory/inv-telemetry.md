# Telemetry parity inventory: analytics, crashlytics, perf

Read-only source inventory, no build or test run. NSH facts come from git tag v0.9.0 in the nsh checkout (checkout HEAD is 408 commits past a nightly tag and differs from v0.9.0 by 320 files, so read it with `git show v0.9.0:`). nsh-upstream is 0.8.0: do not use. "UNVERIFIED" marks statements from knowledge, not source.

Paths: RN = refs/react-native-firebase/packages, FF = refs/flutterfire/packages, SW = native/ios/NshFirebase/Sources/NshFirebase/NshFirebase.swift, JV = native/android/src/main/java/dev/nsh/firebase/NshFirebase.java.

## 0. Decisive structural findings

1. **The native tier is unreachable from a packaged NSH app.** `createTier()` is native only when `host.available()` (tsx/core/tier.ts:59-61), which needs an embedding app's handler or event (nsh v0.9.0 crates/nsh-core/src/host_channel.rs HostBridge::available; crates/nsh-engine/src/host_channel.rs send/handle set `configured`). `nsh package` builds standalone apps with no embedder and no Gradle or Swift (docs/dev/embedding.md:3,18-19). Handlers are registered only in examples/host-ios/Sources/HostController.swift:5-25 (the registration extension is not in the Swift package) and examples/host-android MainActivity.java:60. So analytics/crashlytics/perf native calls never run in packaged iOS/Android/macOS apps.
   - Path: an nshm Rust crate with `#[native_module]`, compiled into the app. Android: `[package.metadata.nsh.android] libraries/application/permissions` (website/docs/nshm.md "What the packaged app needs"), with Maven closure vendored by `nsh-native-deps android add --crate` (../native-deps/README.md), JNI through `nsh::with_env`, plus our own jar. Apple: static xcframeworks from `build.rs`, `ios.linkerArgs = ["-ObjC", ...]`, objc2 (FIRAnalytics, FIRCrashlytics, FIRPerformance are ObjC APIs). No Gradle plugins exist there, so google_app_id, gcm_defaultSenderId and com.google.firebase.crashlytics.mapping_file_id resources must be written to the app's android/res/values.
2. **Desktop and web: `getAnalytics()` throws synchronously.** Pure tier and no transport gives core/invalid-argument (tsx/analytics/client.ts:56-61, 347-360). An app calling it at module scope dies on Linux, Windows, web, macOS, and on packaged iOS/Android.
3. **No config is both native-on-mobile and MP-elsewhere.** Passing mp/collector/transport sets wantsPure and disables the native SDK on iOS/Android (client.ts:351-359).
4. **Any embedder flips the tier.** An embedding app with unrelated handlers makes host.available() true; firebase posts then drop silently (nsh-engine host_channel.rs start_request, log::debug) and calls fail core/host-error "handles no".
5. **macOS has no native path.** Package.swift:6-8 declares iOS only, NshAppView is UIKit only, nothing registers macOS handlers; the `#else` branches in SW are dead. FirebasePerformance has no macOS support (FF firebase_performance has no macos dir; RN perf/ios/RNFBPerf/RNFBPerfHelper.m gates Catalyst). Analytics and Crashlytics do (FF has macos dirs for both).
6. **Rust has no real host.** HostChannel (crates/nsh-firebase-core/src/host.rs:17-24) has only test impls; its futures must be Send, while nsh_core host_call awaits Answer<T>, which holds Rc (nsh-core element/task.rs:978), so it is !Send. Either drop the Send bound or bridge with spawn + oneshot. host_post exists and is fire-and-forget. Rust also has two unrelated types (Analytics, NativeAnalytics) and no get_analytics.

## 1. Host wire trace

| Handler | TSX/Rust sends | iOS reads -> reply | Android reads -> reply | Verdict |
|---|---|---|---|---|
| analytics.logEvent (post) | {name, params} client.ts:117, client.rs:225 | name, params SW:150-156 -> nil | name, params Bundle JV:209 -> true | Match for scalars. Numbers always putDouble (JV:892), RN coerces level/quantity/index etc to long. Lists become String.valueOf (JV:894): items would be destroyed. iOS passes arrays through |
| analytics.setUserId (post) | {userId: string or null} | nullable OK SW:158 | str() turns null to "" JV:216,915 | BUG Android: clear does not pass null |
| analytics.setUserProperty (post) | {key, value: string/number/bool} client.ts:122, client.rs:250 | {name, value as? String} SW:162-166 | {name, value} str() JV:221 | BUG both platforms: key vs name; non-string value becomes nil (iOS, clears) or "" (Android) |
| analytics.logScreenView (post) | {screenName, screenClass} client.ts:130, client.rs:239 | {name, class} SW:170-171 -> {logged} | {screenName, screenClass} JV:225 -> true | BUG iOS: empty screen_view |
| analytics.setConsent (post) | strings granted/denied or null client.ts:134, client.rs:268 | as? Bool SW:356 -> {set:0} | strings JV:877 -> true | BUG iOS: always ignored, including a denial |
| analytics.setDebugViewEnabled (post) | {enabled} client.ts:143, client.rs:280 | absent SW:25-61 | absent JV:142-164 | BUG: post dropped, no error |
| perf.startTrace (call) | {name} | name; validated SW:178-192 -> {id} | name -> {id} | Match. Android does not validate. nsh_probe is sent as a real trace |
| perf.stopTrace (call) | {id} only perfmon.ts:83, perf.rs:190 | id SW:198 -> nil | id JV:253 -> true | BUG: metrics and attributes never cross; second stop rejects core/host-error |
| perf.recordHttpMetric (post) | whole NetworkEvent | url, method, status, requestBytes, responseBytes SW:364 | same JV:331 | BUG: start then stop at once (SW:386-387, JV:344-345); durationMs, startedAtMs, error ignored; failure invisible because posted |
| crashlytics.log (call) | {message} | SW:560 -> {} | JV:273 -> true | Match |
| crashlytics.setUserId | {id} | SW:567 | JV:278 | Match |
| crashlytics.setCustomKey | {key, value} | SW:569 | JV:509 (typed) | Match |
| crashlytics.recordError | {code, message, stack?} | SW:575 NSError domain+code, stack only logged | JV:527 exception with parsed frames | BUG iOS grouping, see B12. TS code is any finite number, Rust i64 |
| crashlytics.sendUnsentReports | null | SW:587 | JV:286 | Match |
| crashlytics.didCrashDuringPreviousExecution | null | {crashed} SW:591 | {crashed} JV:290 | Match |

Reply shapes differ per platform (nil, {}, {logged:true}, {set:n} vs true) but clients ignore them. Error codes: both platforms can only reject with a message string, so every native failure is core/host-error; there is no analytics/*, perf/* or crashlytics/* native code. Crashlytics pure code is crashlytics/unavailable (tsx/crashlytics/index.ts:12, crates types.rs:4) while AGENTS.md says core/unavailable. All analytics natives and recordHttpMetric are posts, so a failing handler is never seen; convert them to calls returning Promise/Result, as both references do.

## 2. Analytics matrix

Status columns: TSX / Rust / iOS / Android.

| API | RN line (analytics/lib/index.ts) | FF line (firebase_analytics.dart) | TSX | Rust | iOS | Android | Needs SDK | Pure (GA4 MP) | Priority |
|---|---|---|---|---|---|---|---|---|---|
| getAnalytics / instance singleton | 966 | 51 | broken (throws, new instance per call) | missing | - | - | no | yes | core |
| isSupported | 1915 | 56 | missing | missing | - | - | no | yes | secondary |
| initializeAnalytics / settings | 973,1936 | - | missing | missing | - | - | no | web only | niche |
| logEvent | 182 | 100 | partial (scalars, void) | partial | ok | partial | yes | yes | core |
| items / nested array params | types Item | items arg 100 | missing (validate.ts:90) | missing (validate.rs:94) | passes through | destroyed JV:894 | yes | yes | core |
| setAnalyticsCollectionEnabled | 230 | 185 | missing | missing | missing | missing | yes | yes (drop + stop) | core |
| setSessionTimeoutDuration | 240 | 1270 | missing | missing | missing | missing | yes | yes (local session) | secondary |
| getAppInstanceId | 262 | 62 | missing | missing | missing | missing | yes | client_id | core |
| getSessionId | 266 | 68 | missing | missing | missing | missing (RN bounds both with 60 s timeout) | yes | generated id | secondary |
| setUserId(null clears) | 270 | 196 | ok | ok | ok | broken clear | yes | yes | core |
| setUserProperty(null clears) | 278 | 217 | broken | broken | broken | broken | yes | yes | core |
| setUserProperties | 292 | - | missing | missing | missing | missing | yes | yes | core |
| resetAnalyticsData | 329 | 245 | missing | missing | missing | missing | yes | new client_id, clear queue | core |
| setConsent (4 types) | 333 | 147 | ok call | ok call | broken | ok | yes | partial: MP consent.ad_user_data/ad_personalization not sent (transport.ts:22) | core |
| consent functionality/personalization/security storage | types 816-823 | 147 | missing | missing | n/a | n/a | no | web gtag only | niche |
| logScreenView(params) | 381 | 769 | partial (positional, no extras) | partial | broken | ok | yes | yes | core |
| setDefaultEventParameters | 850 | 170 | missing | missing | missing | missing | yes | yes (merge locally) | secondary |
| logTransaction (StoreKit 2) | 1338 | 1257 | missing | missing | missing | n/a (RN rejects) | yes | no | niche |
| initiateOnDeviceConversion... email/phone/hashed x4 | 860-920 | 1278-1329 | missing | missing | missing | n/a (RN rejects) | yes | no | niche |
| getGoogleAnalyticsClientId | 980 | - | clientId field | client_id() | - | - | no | yes | niche |
| setDebugViewEnabled (ours) | - | - | broken no-op | broken no-op | no handler | no handler | launch arg / adb only (UNVERIFIED) | event param debug_mode | niche |
| default collection/consent flags at build time | analytics/android/build.gradle:84-113 | - | missing | missing | missing (Info.plist keys) | missing (manifest metadata) | yes | n/a | secondary |

### Event helpers

All absent as named helpers in TSX and Rust. All are client-side sugar over logEvent, work on every target, nativeRequired false. The ones listing `items` are blocked until items are supported. FF also takes parameters and callOptions, and enforces currency when value is set (firebase_analytics.dart _requireValueAndCurrencyTogether).

| Helper | RN | FF | Event | Params | Possible now through logEvent |
|---|---|---|---|---|---|
| logAddPaymentInfo | 366 | 255 | add_payment_info | items,currency,value,coupon,payment_type | without items only |
| logAddShippingInfo | 394 | 287 | add_shipping_info | items,currency,value,coupon,shipping_tier | without items only |
| logAddToCart | 413 | 320 | add_to_cart | items,currency,value | without items only |
| logAddToWishlist | 428 | 352 | add_to_wishlist | items,currency,value | without items only |
| logAdImpression | - | 383 | ad_impression | ad_platform,ad_source,ad_format,ad_unit_name,value,currency (FlutterFire only) | yes |
| logAppOpen | 443 | 415 | app_open | none | yes |
| logBeginCheckout | 447 | 435 | begin_checkout | items,currency,value,coupon | without items only |
| logCampaignDetails | 462 | 466 | campaign_details | source,medium,campaign,term,content,aclid,cp1 | yes |
| logEarnVirtualCurrency | 479 | 502 | earn_virtual_currency | virtual_currency_name,value | yes |
| logGenerateLead | 496 | 529 | generate_lead | currency,value | yes |
| logJoinGroup | 511 | 557 | join_group | group_id | yes |
| logLevelEnd | 524 | 623 | level_end | level,success | yes |
| logLevelStart | 537 | 603 | level_start | level | yes |
| logLevelUp | 550 | 581 | level_up | level,character | yes |
| logLogin | 563 | 648 | login | method | yes |
| logPostScore | 576 | 673 | post_score | score,level,character | yes |
| logSelectContent | 589 | 923 | select_content | content_type,item_id | yes |
| logPurchase | 602 | 701 | purchase | items,currency,value,coupon,affiliation,shipping,tax,transaction_id | without items only |
| logRefund | 617 | 1181 | refund | as purchase | without items only |
| logRemoveFromCart | 632 | 740 | remove_from_cart | items,currency,value | without items only |
| logSearch | 647 | 882 | search | search_term,number_of_nights/rooms/passengers,origin,destination,start_date,end_date,travel_class | yes |
| logSelectItem | 660 | 793 | select_item | items,content_type,item_list_id,item_list_name | without items only |
| logSetCheckoutOption | 673 | - | set_checkout_option | checkout_step,checkout_option (RNFB only, legacy) | yes |
| logSelectPromotion | 690 | 820 | select_promotion | items,creative_name,creative_slot,location_id,promotion_id,promotion_name | without items only |
| logShare | 707 | 946 | share | content_type,item_id,method | yes |
| logSignUp | 720 | 973 | sign_up | method | yes |
| logSpendVirtualCurrency | 733 | 994 | spend_virtual_currency | item_name,virtual_currency_name,value | yes |
| logTutorialBegin | 750 | 1020 | tutorial_begin | none | yes |
| logTutorialComplete | 754 | 1033 | tutorial_complete | none | yes |
| logUnlockAchievement | 758 | 1051 | unlock_achievement | achievement_id | yes |
| logViewCart | 775 | 853 | view_cart | items,currency,value | without items only |
| logViewItem | 790 | 1076 | view_item | items,currency,value | without items only |
| logViewItemList | 804 | 1104 | view_item_list | items,item_list_id,item_list_name | without items only |
| logViewPromotion | 817 | 1129 | view_promotion | items,location_id,creative_name,creative_slot,promotion_id,promotion_name | without items only |
| logViewSearchResults | 833 | 1161 | view_search_results | search_term | yes |
| logInAppPurchase | - | 1220 | in_app_purchase | iOS only; our validator reserves this name (tsx/analytics/validate.ts:25), so needs a bypass | no (reserved) |

### Pure tier (Measurement Protocol) defects

- client_id lives only in memory by default (tsx client.ts:197, crates client.rs:51): every launch is a new GA4 user. Persist in NSH Storage / EngineStore.
- No persisted queue, no flush on background or quit; flush() sends one batch of at most 20 and obeys backoff (client.ts:295-303).
- Rust never auto-flushes: no timer, only poll()/flush() (client.rs:180-206) versus TSX armTimer (client.ts:332). Parity break.
- No session_id / engagement_time_msec: GA4 reports need them for session and realtime attribution (UNVERIFIED).
- MP answers 2xx for invalid payloads (UNVERIFIED); /debug/mp/collect is not offered.
- Only the web-stream form (measurement_id + client_id); no firebase_app_id + app_instance_id form.
- Validators accept user property names to 40 characters and any value length; GA limit is 24 (FF firebase_analytics.dart:217-235). No 25-param or 100-char value limit.
- An MP api_secret in a client is extractable; document or support a proxy URL.

## 3. Crashlytics matrix

No REST ingestion exists, so every row needs an SDK. The Apple SDK covers iOS and macOS, Android SDK Android; Linux/Windows/web must be safe no-ops or typed unavailability, never a throw from global handlers.

| API | RN (crashlytics/lib/index.ts) | FF | TSX | Rust | iOS | Android | Priority |
|---|---|---|---|---|---|---|---|
| getCrashlytics | 170 | 34 | ok | new(host) only | - | - | core |
| crash() | 73 | 65 | missing | missing | missing | missing | core |
| setCrashlyticsCollectionEnabled | 147 | 204 | missing | missing | missing | missing | core |
| isCrashlyticsCollectionEnabled | types | 43 | missing | missing | missing | missing | core |
| checkForUnsentReports | 64 | 54 | missing | missing | missing | missing | core |
| deleteUnsentReports | 182 | 71 | missing | missing | missing | missing | core |
| sendUnsentReports | 141 | 187 | ok | ok | ok | ok | core |
| didCrashOnPreviousExecution | 81 | 76 | ok | ok | ok | ok | core |
| log | 85 | 181 | ok | ok | ok | ok | core |
| setAttribute / setAttributes | 89,105 | 232 setCustomKey | ok (typed) | ok | ok | ok | core |
| setUserId | 115 | 216 | ok | ok | ok | ok | core |
| recordError(Error, jsErrorName?) | 125 | 81 | partial: {code,message,stack} not an Error | partial | broken grouping | partial | core |
| recordError fatal / reason / information | handlers.ts crashWithStack | 81 | missing | missing | missing | missing | core |
| Global JS/Rust fatal handler | handlers.ts setGlobalErrorHandler | recordFlutterFatalError 168 | missing | missing | host onError only logs (HostController.swift) | setErrorListener only logs (MainActivity.java) | core |
| Unhandled rejection handler | handlers.ts | PlatformDispatcher (app code) | missing | missing | NSH logs only (nsh-engine script.rs:154-163), no hook | same | secondary |
| Native crash capture (NDK / signal) | app.gradle NDK flag crashlytics_ndk_enabled | yes | - | - | SDK does it | missing: firebase-crashlytics-ndk not in native/android/build.gradle:19-31 | core |
| dSYM / native symbol / JS map upload | ios_config.sh | yes | missing | missing | missing | missing (fixed zero build id in host) | secondary |
| Auto-collection build flags | firebase-schema.json:65-82 | - | missing | missing | missing | missing | secondary |

NSH v0.9.0 gives apps no JS global error or rejection hook: uncaught errors go to the embedder only (NativeShell.swift onError, NshView.setErrorListener), message string only. Standalone packages need ErrorBoundary wrappers in app code, a Rust panic hook in the nshm for Rust, and an upstream hook for JS. Android's recordException is non-fatal; a fatal needs rethrow or RN's record, wait, terminate barrier (ReactNativeFirebaseCrashlyticsFatalExit.java).

## 4. Performance matrix

There is no public ingestion API; SDK needed for Firebase console data. Pure keeps local records or an NDJSON sink. Apple SDK: iOS yes, macOS no. Web: the JS SDK is not embeddable here, so pure.

| API | RN (perf/lib/index.ts) | FF | TSX | Rust | iOS | Android | Status | Priority |
|---|---|---|---|---|---|---|---|---|
| getPerformance / initializePerformance | getPerformance | 20 | createPerfmon(tier) only | Perfmon::new(host, transport) | - | - | partial | secondary |
| setPerformanceCollectionEnabled / dataCollectionEnabled | setter | 61 | missing | missing | forced true at configure SW:83 | missing | missing | core |
| isPerformanceCollectionEnabled | getter | 52 | missing | missing | missing | missing | missing | core |
| instrumentationEnabled (iOS) | getter/setter | - | missing | missing | forced true SW:82 | n/a (Gradle) | missing | secondary |
| newTrace / trace | trace() | 73 | startTrace only (async) | start_trace | ok | ok | partial | core |
| Trace.start / stop | sync | 35,47 | ok, double stop errors | same | ok | ok | partial | core |
| putMetric / setMetric | Trace.ts | 65 | local only | local only | never sent | never sent | broken | core |
| incrementMetric | Trace.ts | 56 | missing | missing | missing | missing | missing | core |
| getMetric / getMetrics | Trace.ts | 73 | missing | missing | - | - | missing | secondary |
| removeMetric | Trace.ts | - | missing | missing | - | - | missing | niche |
| putAttribute | MetricWithAttributes.ts | 93 | local only, no limits (40/100/5) | same | never sent | never sent | broken | core |
| getAttribute(s) | same | 108-111 | missing | missing | - | - | missing | secondary |
| removeAttribute | type only | 101 | missing | missing | missing | missing | missing | niche |
| newHttpMetric + start/stop | httpMetric() | 80,76,88 | missing (record after) | missing | ~0 ms | ~0 ms | broken | core |
| http code / request size / response size | setters | 42-66 | event fields | event fields | ok | ok | partial | core |
| setResponseContentType | setter | 58 | missing | missing | missing | missing | missing | secondary |
| HttpMetric attributes | yes | 108-126 | missing | missing | missing | missing | missing | secondary |
| Screen trace newScreenTrace/startScreenTrace | yes, Android only (RN throws on iOS, ScreenTrace.ts) | - | missing | missing | unsupported by SDK | FrameMetricsAggregator + _st_ trace (RN ScreenTrace.java); needs presenting activity | missing | secondary |
| Auto app start / foreground / network | SDK | SDK | - | - | NSURLSession swizzle | network auto needs Gradle plugin | partial | secondary |
| Monitor, aggregates, BatchingTransport, HttpLineTransport | - | - | ours | ours | - | - | extra | keep |

HTTP timing plan: handlers firebase.perf.startHttpMetric {url, method} -> {id} before the fetch and stopHttpMetric {id, httpResponseCode, requestPayloadSize, responsePayloadSize, responseContentType, attributes} after the body; drive from instrumentFetch / instrumented_send. No SDK back-dating API exists (UNVERIFIED), so recordHttpMetric cannot be repaired in place. On iOS NSH fetch is NSURLSession (v0.9.0 crates/nsh-platform-ios/src/net.rs:1) and SDK instrumentation is on, so explicit metrics may be double counted: default explicit off there, or use one source (swizzle coverage UNVERIFIED). On Android fetch is HttpURLConnection (Net.java:18) and there is no bytecode plugin, so explicit metrics are the only source.

## 5. Bugs

Known, confirmed: B1 iOS setConsent (SW:356). B2 setUserProperty key/name (client.ts:122, client.rs:252 vs SW:162, JV:221). B3 iOS logScreenView keys (SW:170). B4 HTTP metrics start/stop after (SW:386, JV:344). B5 setDebugViewEnabled no handler. B6 no Rust HostChannel (host.rs:17). B7 Android requestPermission: appContext is the application context (JV:140), activity() can never find an Activity (JV:772-776, 907). B8 Android App Check debug only (JV:537-541, build.gradle:29-30).

New:
- B9 getAnalytics throws on pure tier with no config (client.ts:56). Crash on Linux/Windows/web/macOS and packaged mobile.
- B10 mp/collector config disables the native SDK (client.ts:351-359).
- B11 trace metrics and attributes dropped on native (perfmon.ts:82-84, perf.rs:187-192, SW:196-203, JV:252-262).
- B12 iOS recordError builds NSError with a fixed domain and caller code (SW:583): Crashlytics groups NSErrors by domain and code (UNVERIFIED), so unrelated errors merge; stack goes to the log only (SW:580). Use ExceptionModel.
- B13 perf collection forced on each launch (SW:81-84): overrides a stored opt-out or Info.plist setting. Privacy.
- B14 perf probe records a real nsh_probe trace on every run and caches a transient failure as pure for good (perfmon.ts:114-134, perf.rs:283-308).
- B15 iOS dispatch has no configured guard for telemetry: Crashlytics.crashlytics() (SW:558) with no FirebaseApp raises an ObjC exception (UNVERIFIED) and kills the app. Android catches (JV:310).
- B16 Android setUserId(null) sends "" (JV:216).
- B17 Android numbers all Double and lists stringified (JV:885-897).
- B18 NSURL secrets: HttpLineTransport and NetworkEvent.url carry the full URL including ?key= and ?auth= (instrument.ts:28, perf/transport.ts:42, instrument.rs:34). Breaks the AGENTS rule on API keys/tokens.
- B19 instrumentFetch records inside try (instrument.ts:21-41): a throwing listener, or missing crypto.randomUUID on an insecure web origin, turns a successful response into a rejected fetch and records twice. Rust records after.
- B20 durationMs differs: TSX stops at headers (instrument.ts:33), Rust after the body; Rust ttfb always None; TSX maps content-length 0 to null.
- B21 Rust Analytics never auto-flushes (client.rs:180).
- B22 client_id not persisted by default; getAnalytics builds a new queue and id per call.
- B23 Android init falls back to fake demo-nsh options when google-services.json is missing (JV:63-71,100) and takes client[0] whatever the package name (JV:123): production telemetry lost or misrouted with no error.
- B24 firebase-crashlytics-ndk missing, so NSH's Rust native crashes on Android are not captured.
- B25 Trace.stop() twice: native rejects "unknown trace id", pure records twice (perfmon.ts:69). References make it a no-op.
- B26 registerHandlers for NshAppView exists only in the example host, so the shipped Swift package does not connect itself.
- Existing tests lock in current behavior and must change with it: examples/tsx-app/tests/analytics.test.tsx:273-289 (posts, including setDebugViewEnabled, B5) and :292 (the B9 throw); perf.test.tsx:180-196 (nsh_probe B14, stopTrace with only an id B11). No test covers the setUserProperty key/name wire (B2).

## 6. Work order

1. Packaged native bridge (nshm crate, native-deps, res/values) shared by all products; Send-free Rust host; tier check by a firebase handshake (for example firebase.core.capabilities), not host.available().
2. Safe defaults: getAnalytics cached, native if bridge answers, MP if configured, otherwise a logged no-op. Crashlytics/perf on unsupported targets resolve or fail with one code and never reject unhandled from automatic handlers.
3. Fix wire: one schema table, calls not posts, {code,message} error convention, fixes B1-B5, B11, B16, B17.
4. Toggles and lifecycle: analytics/crashlytics/perf collection, unsent reports, resetAnalyticsData, app instance and session ids. Remove B13.
5. items + all helpers, default params, user properties.
6. crash(), fatal flag, ExceptionModel, NDK, error listeners, Rust panic hook.
7. Trace metrics/attributes/increment, HttpMetric start/stop, Android screen traces.
8. Pure MP: persistence, session_id, consent, lifecycle flush, Rust timer.
