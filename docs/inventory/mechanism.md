# How an NSH 0.9 nshm carries the real Firebase SDKs

Method: source reading plus static inspection of downloaded SDK files. Nothing was built, linked, packaged or run. [V] = read in source or measured; [U] = not verified, needs the CI spike in section 11.

Path roots:
- NSH = nsh-v0.9.0 (git archive of tag v0.9.0, commit 24aaed6, from the nsh checkout; nsh-upstream is 0.8 and was not used)
- FB = this repository
- FI = FB/native/ios/NshFirebase/.build/checkouts/firebase-ios-sdk (13.1.1, git-ignored)
- AARS = aars (BoM 35.1.0 closure)

## 1. Verdict

Feasible with NSH's supported hooks; no NSH fork needed. Shape:

1. One Rust nshm, crate and TSX name "nsh-firebase", holding the TSX. Cheapest layout: add Cargo.toml and src/lib.rs to FB/tsx, so "nsh add --path .../tsx" and tsx/nsh.json stay. NSH requires the Cargo and nsh.json names and versions to match (NSH crates/nsh-cli/src/nshm/manifest.rs:60-115) [V]. The module must register something or NSH treats the crate as TSX-only (rust_app.rs "registers_nothing") [V].
2. One wire protocol: the existing firebase.* names. Call (name, JSON args) gives one completion; events are (name, JSON). The 769-line Swift and 937-line Java dispatchers in FB/native become the bridge instead of being rewritten.
3. Apple: @_cdecl Swift in a static archive, built in CI, downloaded by a -sys crate's build.rs with a pinned SHA-256.
4. Android: JNI to a committed glue AAR; Maven closure in a few carrier crates.
5. Linux, Windows, web: the module registers with available() = false; build.rs returns early; nothing native links. Native-only products give core/unavailable.

Cost to state in the docs: any TSX app using a Rust nshm needs Rust to package (plus Xcode or NDK), because the prebuilt runners only cover official nshm (NSH website/docs/nshm.md, packaging.md) [V]. To keep a toolchain-free pure package, publish the native half as a separate nshm. Recommendation: one package; the user asked for a suite that works after install.

## 2. Tier selection, keeping host.call hosts

Today FB/tsx/core/tier.ts createTier() is host.available() ? NativeTier : PureTier; Rust has trait FirebaseHost in FB/crates/nsh-firebase-core/src/host.rs [V]. New order:

1. host.available(): existing embedding host, unchanged.
2. else await import("nsh-firebase/native") in a try; if available(): BridgeTier.
3. else PureTier.

Use import(), not a static import: an embedding host with a prebuilt NSH runtime has no such module. The bundler keeps import() of a module that is not linked (NSH crates/nsh-bundler/src/bundle.rs:2254, 2306-2317, seen for the "targets" case) [V]; rejection inside an embedding host is [U]. createTier() is synchronous, so BridgeTier resolves the import inside call(); on() must queue its subscription until then.

Rust: implement FirebaseHost over the same bridge; install from the native_module entry. Do not touch the pure transports.

available() must be false when headless (nsh test) and when the bundle has no identifier. The macOS slice is linked by every Mac command because NSH builds and RUNS a describe program on the host (rust_app.rs describe() ~3717, write_describe ~4178) [V]. So registration must do no Firebase work; configure only on first call.

## 3. Rust to native and back

Apple C ABI (precedent shipping today: ../widgets/build.rs, swift/Bridge.swift, src/platform/apple.rs) [V]:

    nshfb_set_callbacks(complete: fn(u64, bool, *const c_char), event: fn(*const c_char, *const c_char))
    nshfb_call(id: u64, name: *const c_char, json: *const c_char)

Swift hops to the main actor, replies once, and passes strings valid for the callback only. Rust keeps a map of id to futures oneshot; remove on completion, cancel or timeout, so a double reply is ignored. A Task that never replies would hang: every call gets a deadline except interactive sign-in, which gets cancel. objc2 is rejected: Auth, Storage, Functions, Firestore's API and AI Logic are Swift targets (FI/Package.swift).

Android: jni with ndk_context, which NSH sets before any app code runs (NSH crates/nsh-platform-android/src/context.rs) [V]. Load classes through the application Context's class loader on Rust threads. Java calls back through static native methods wrapped for UnsatisfiedLinkError (precedent ../bluetooth) [V].

Events to TSX: a #[module] fn taking Callback<T> and CallCx, cx.start(task) draining an mpsc receiver, listener.post, cx.on_cleanup (NSH crates/nsh-extra/src/location/mod.rs:626-680, push/mod.rs) [V]. Events to Rust: the existing bus.rs. Subscription identifiers must be part of the event name for Firestore and Database listeners.

wasm: use futures channels, not tokio; the module body is cfg'd to the unavailable stub.

## 4. Apple: making Firebase linkable

### Build (CI, macOS, Xcode 26.2+)
Firebase 13.1.1 needs Xcode 26.2+. Per triple (aarch64-apple-ios, aarch64-apple-ios-sim, x86_64-apple-ios, aarch64-apple-darwin, x86_64-apple-darwin): build the Swift package, then merge the static objects and the binary frameworks' archives. SPM binaries checked are static ar with macOS slices: FirebaseFirestoreInternal ios-arm64 is 14,027,776 bytes, macOS universal 28,182,408 [V]. grpc-binary 1.83.1 and abseil-cpp-binary are separate dependencies whose artifacts are NOT in the local checkout, so their linkage, slices and BoringSSL prefixing are [U].

Add to Package.swift: FirebaseAuth, FirebaseDatabase, FirebaseStorage, FirebaseAILogic, FirebaseInAppMessaging, FirebaseAppDistribution.

Split archives per product (core, auth, firestore, ...) so cargo features keep the Firestore weight out of apps that do not use it. Glue Swift must be split the same way; one dispatcher that imports every product forces all of them in.

### Storage
crates.io's 10 MB crate limit rules out shipping these. build.rs downloads release assets, pinned SHA-256 in the crate, shared cache directory, NSH_FIREBASE_APPLE_DIR override for offline. Precedent: vendored skia-bindings' binary cache (../skia/vendor/skia-bindings/build_support/binary_cache) [V exists].
Release order matters: hashes live inside the crate, so artifacts must be built and uploaded BEFORE the crates publish. Today's changelog-release workflow goes tag, release, publish. Give artifacts their own tag (apple-sdk-13.1.1-N) so ordinary releases reuse them.
docs.rs: return early when DOCS_RS is set.

### Link lines (build.rs)
- rustc-link-search=native, rustc-link-lib=static:+whole-archive=NAME. Whole-archive is what keeps ObjC categories and Firebase's +load registration. rustc-link-arg does not reach the final binary from a dependency; NSH offers [package.metadata.nsh] ios.linkerArgs (rust_app.rs write_link_args ~3512), iOS only, no macOS equivalent [V]. So do not depend on -ObjC; set it on iOS as backup only.
- c++, z, sqlite3; Security, SystemConfiguration, CFNetwork, Network, StoreKit, UIKit or AppKit, SafariServices (iOS), QuartzCore and MobileCoreServices (iOS, Performance) per FI/Package.swift.
- Swift search paths SDK/usr/lib/swift and TOOLCHAIN/lib/swift/PLATFORM; clang_rt for __isPlatformVersionAtLeast, as widgets does.
- Deployment targets: NSH sets iOS 15.0, macOS 14.0 (rust_app.rs:6166, apple.rs:98-108) [V]. Plain cargo in our CI does not: set MACOSX_DEPLOYMENT_TARGET there or Swift concurrency may want an @rpath back-deploy library [U].
- NSH does not embed dynamic frameworks, so every slice must be static.
- Release runners use opt-level z and fat LTO (rust_app.rs:3844); foreign archives are unaffected by LTO [U].

### Resources, privacy
NSH copies no SPM resource bundles. In 13.1.1 the only non-privacy resources are In-App Messaging's default UI (FI FirebaseInAppMessaging/iOS Resources; lookup in Sources/DefaultUI/FIRIAMDefaultDisplayImpl.m:76-106). FIAM therefore needs our own messageDisplayComponent. The app's ios.privacyManifest is app-level only (packaging.md 1200-1244): document an nsh.json snippet.

### Config
initializeApp(options) builds FirebaseOptions in Swift; no plist in the repo. Analytics' automatic startup wants GoogleService-Info.plist at launch in many set-ups; with programmatic options verify in the spike [U]. CFBundleURLTypes for phone and Google sign-in goes through nsh.json "schemes" (app-level).

## 5. Android

### Closure, measured for BoM 35.1.0 [V]
212 modules, 203 files, 40.7 MB, 24,602 classes. Static replay of NSH's checks over all files:
- no tools: directives, unsupported elements, Application class, minSdk above 26, minCompileSdk above 35 (max 34), res without R.txt: none found;
- duplicate AAR manifest packages: none;
- duplicate classes: exactly one pair, datastore-core-android vs datastore-core-jvm 1.1.7 (103 classes). Drop the jvm jar; Gradle picks one by variant;
- native libs: crashlytics-ndk and datastore, both cover all four ABIs;
- two providers: FirebaseInitProvider and androidx.startup, both ${applicationId}-scoped.
No raised targetSdk is needed. The check script is tools/aarcheck.py (a replay, not NSH itself). NSH dexes with d8, multidex merge (android/libraries.rs:1006-1033) [V].

FB currently sets minSdk 28 in native/android; NSH's is 26 (android.rs:67), so the glue must be 26 compatible.

### Carrier crates
The common base alone is 8.64 MB, so "AARs inside each product crate" breaks the 10 MB limit for most products. Deltas over base (MB): analytics 5.97, auth 4.66, database 1.22, firestore 10.54, storage 0.83, functions 1.76, messaging 1.33, remote config 0.22, crashlytics+ndk 3.17, perf 5.04, app check 0.7-1.1, FIAM 10.65 (with display UI 15.3), AI 3.63. Large shared items: guava 2.98, rxjava 2.36, protolite 1.6, play-services-base 0.61.

Use: nsh-firebase-android-base (8.6), -common (guava, protolite, protobuf, play-services-base, okhttp, grpc), -firestore, -auth, -analytics, -messaging-etc, -inappmessaging. Each lists its files under [package.metadata.nsh.android] libraries; NSH reads that from every resolved crate, including feature sections (module_meta.rs:254-294) [V]. Split points are a proposal; verify each with cargo package --list size. Own UI for FIAM drops the display module on both platforms (15.3 to 10.65) and matches the Apple limit.

AARs must be in the crate directory: libraries are paths relative to Cargo.toml and read at package time. A build.rs download does not fit. All carriers must share one lock and use = versions: two versions of one library are an error (libraries.rs:560 choose) [V]. Fetch at publish time in CI by hash, do not commit 40 MB to git; but then a path or git dependency has no AARs unless a fetch script ran first.

### Our glue AAR
Committed, with .sources hash and check script (precedent ../widgets/scripts/build-aar.sh, check-aar.sh) [V]. Contains NshFirebase.java, NshFirebaseMessagingService and its manifest entry, res/values with the Crashlytics mapping file id, R.txt.

### google-services values
aapt2 compiles android/res next to the app's nsh.json (android.rs:391-394, 619-800) [V]. Provide a script that turns google-services.json into android/res/values/google-services.xml, git-ignored by the app. Alternative with no file: initializeApp(options) calls FirebaseApp.initializeApp(context, options); FirebaseInitProvider then just logs that defaults are missing. Analytics needs google_app_id as a resource [U], as does reliable FCM wake from a killed process.

### Not available
- ProGuard: NSH does not shrink, so none needed.
- Performance's Gradle bytecode instrumentation: automatic HTTP traces will not exist; manual traces and HttpMetric work. Say so.
- Crashlytics: symbols for libnsh.so are uploaded separately; the Gradle plugin does not run.

## 6. Push

Use nsh-extra's push feature (NSH crates/nsh-extra/src/push) on iOS and Android.
- iOS: on_event(Token) bytes to Messaging.apnsToken; set FirebaseAppDelegateProxyEnabled=false through crate ios.infoPlist. NSH owns the UNUserNotificationCenter delegate and allows a single foreign handler, already used by nsh-extra push, so we must go through nsh-extra. aps-environment comes from the app's profile.
- Auth ignores part of this: FirebaseAuth swizzles app and scene delegates (FI FirebaseAuth/Sources/Swift/Auth/Auth.swift:1671-1672, 1753). With the proxy off, phone auth needs setAPNSToken, canHandleNotification and canHandle(url) forwarded by us. Test that turning the proxy off disables it.
- Android: PushProvider plus our FirebaseMessagingService. When FCM wakes a dead process libnsh is not loaded (loadLibrary is in Native.java:6, reached through NshView), so no JS or Rust background handler can run. Persist and deliver at next start. This is a real gap against RNFB and FlutterFire.
- macOS: NshAppDelegate (NSH crates/nsh-platform-macos/src/app.rs:868-960) has no remote-notification callbacks, and nsh-extra push is unavailable. Leave Firebase's own swizzler on for macOS, or class_addMethod on the delegate class [U].

## 7. macOS keychain: the main macOS risk

Auth, Installations (through GoogleUtilities) and Messaging set kSecUseDataProtectionKeychain (FI FirebaseAuth/Sources/Swift/Storage/AuthKeychainServices.swift:246, 274; GoogleUtilities GULKeychainStorage.m:244, GULKeychainUtils.m:120; FirebaseMessaging/Sources/Token/FIRMessagingAuthKeychain.m:71) [V]. From platform knowledge [U], that keychain needs a signed app with an application identifier or keychain-access-groups entitlement; an ad hoc signed app gets errSecMissingEntitlement (-34018). Consequence: on macOS "nsh run" and unsigned packages, Auth persistence and Installations, and through it Messaging, Remote Config and probably others, can fail. Apps need nsh package --sign with --profile (packaging.md:91) and macos.entitlements keychain-access-groups, which is team-specific and so app-level. The bridge must return a coded error, and available() must not be made true product-wide where it would shadow a pure tier that works: on macOS prefer the pure tier per product for Auth, Firestore, Database, Storage and Functions unless the app opts in to native.

## 8. Product matrix

| Product | iOS | Android | macOS | Linux/Windows/web |
|---|---|---|---|---|
| Auth, Firestore, Database, Storage, Functions, Remote Config, Installations | native | native | native (keychain caveat) | pure where FB has it |
| Analytics | native | native | native slice exists | existing pure behavior, else unavailable |
| Messaging | native | native | native, signed + APNs entitlement | unavailable |
| Crashlytics | native | native | native (SDK builds it) | unavailable |
| App Check | App Attest, DeviceCheck, debug | Play Integrity, debug | App Attest 11.3+ where isSupported, debug | custom/pure if present |
| AI Logic | native | native | native | REST port possible, not present |
| Performance | native | native, manual traces | unavailable (FI/Package.swift:883) | unavailable |
| In-App Messaging | native, own UI | native, own UI | unavailable (Package.swift:766) | unavailable |
| App Distribution | native | extra AAR, not in BoM | unavailable (Package.swift:451) | unavailable |
| ML model downloader | no SPM product | not in BoM 35.1.0 | no | unavailable |
| Dynamic Links | not in SDK 13 | not in BoM 35 | no | do not implement |

Google calls macOS support beta. "100%" must mean the products that still exist. The Android App Distribution and ML downloader versions outside the BoM were not resolved.

## 9. nsh run vs nsh package

- TSX nsh run on iOS and Android uses a shared host with id com.longbridge.nsh.host (run.rs:14, 907-1054). It includes the crates' libraries, manifest entries and plist keys, not the app's Android res. Firebase console registrations keyed to the app id (FCM, API key restrictions, Google sign-in, App Check) do not match. Use "nsh package --run" for those.
- linkerArgs reach both hosts and packages. Rust apps' nsh run builds their own package.
- nsh test is headless: pure tier, or Registry::module::<T>().fake(...).

## 10. Linux and Windows safety

- build.rs exits before any work unless CARGO_CFG_TARGET_OS is ios, macos or android, and reads CARGO_CFG, never cfg!.
- Apple and Android sys crates are target-specific dependencies; jni is never compiled elsewhere.
- Do not use "targets" in nsh.json: it makes static imports fail on other systems. Register the stub instead.
- Callbacks never unwind into C: catch_unwind at each extern "C" edge.
- CI: package for all nine targets, plus a headless nsh test on Linux and Windows asserting available() is false and a native-only call rejects with core/unavailable. See that test fail once.

## 11. Order of work

1. Spike in CI, Core + Installations + Auth + Firestore on iOS simulator, macOS and Android emulator: package a TSX app and make one call against the demo-nsh emulator. This settles every [U] about linking, grpc, whole-archive duplicate symbols, plist-less configure and the keychain. Do this before writing product code.
2. Bridge crate, tier order, Linux/Windows test.
3. Artifact pipeline and carrier crates; extend scripts/publish-crates.sh beyond 13 crates.
4. Products, with Rust and TSX tests landing together.
5. Push, Crashlytics, FIAM UI, App Distribution, AI.
6. Device proofs; only then update README and STATUS.

## 12. What needs the owner

- FCM/APNs, real App Check attestation, Analytics and Crashlytics delivery, Performance upload cannot be proven on demo-nsh and the fake fixtures. Decide whether a private test project may be used through CI secrets; otherwise these stay labeled unverified.
- macOS signing identity and profile for a signed CI proof.
- Publishing new crate names.
- Maven AAR redistribution inside crates: the Play services and measurement AARs carry the Android SDK license, not Apache. Check this before publishing carriers [U]. If it is not acceptable, the fallback is a setup command that downloads the pinned closure into the app and lists it in nsh.json android.libraries. The same question applies to re-hosting FirebaseAnalytics and GoogleAppMeasurement on Apple; the fallback there is build.rs fetching Google's own URLs.
