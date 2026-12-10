# Parity inventory: messaging, in-app-messaging, app-distribution

Read-only source audit, 2026-12-11. Nothing was built or run. "UNVERIFIED" marks anything not read in source.

## 0. Sources and headline

- NSH v0.9.0 = tag `v0.9.0` (77021b708) in the nsh checkout. Its checked-out HEAD (340f32387) does not contain that tag and is 154 commits behind origin/main, so read with `git show v0.9.0:<path>`. nsh-upstream is v0.8.0+15: do not use it. All `nsh:` citations below are the v0.9.0 tag.
- Abbreviations: `ios` = native/ios/NshFirebase/Sources/NshFirebase/NshFirebase.swift, `java` = native/android/src/main/java/dev/nsh/firebase/NshFirebase.java, `svc` = NshFirebaseMessagingService.java, `ts` = tsx/messaging/index.ts, `rs` = crates/nsh-firebase-messaging/src/messaging.rs, `rn` = react-native-firebase/packages, `ff` = flutterfire/packages.
- **The native tier does not exist in a packaged app.** Only examples/host-ios and examples/host-android register `firebase.*` handlers (examples/host-ios/Sources/HostController.swift:8-26, examples/host-android/.../MainActivity.java:55). `nsh package`/`nsh run` runners link neither; `createTier()` then picks PureTier (tsx/core/tier.ts:59) and every messaging call is `core/unavailable`. Rust has no HostChannel implementation at all (crates/nsh-firebase-core/src/host.rs:17; examples/rust-app/src/firebase.rs:31 hard-codes PureHost).
- **NSH 0.9 already ships most of the platform plumbing** in `nsh-extra` feature `push` (nsh:crates/nsh-extra/src/push/mod.rs): APNs registration + raw token (`register`, `on_event`, `PushEvent::{Token,RegistrationFailed,Notification,Background,Press}`), cold-start press retention, background completion with JS promise (25 s), foreground presentation, `PushProvider` for Android FCM. Not referenced anywhere in this repo.
- in-app-messaging and app-distribution: zero code in crates/, tsx/, native/ (native/android/build.gradle:19-32 and Package.swift:20-33 list no such dependency).

## 1. messaging: API matrix

Status is our crates + TSX + native taken together. N = needs platform SDK; P = possible over REST/WebSocket on every target.

| API | RNFB | FlutterFire | Ours (TSX / Rust / iOS / Android) | Status | N/P | Prio |
|---|---|---|---|---|---|---|
| getMessaging / instance | rn messaging/lib/index.ts:696 | messaging.dart instance | ts:161; default app only, no app arg / Rust `Messaging::new(host)` rs:20 | partial | - | secondary |
| isSupported | :1037 | :239 | none (only `tier.kind`/`host.available`) | missing | P (local) | core |
| getToken | :723 (senderId, appName, vapidKey) | :223 | ts:90 / rs:35 / ios:124-135 / java:315; no options; iOS does not check APNs registration (RNFB code `unregistered`) | partial | N | core |
| deleteToken | :708 | :165 | none | missing | N | core |
| onTokenRefresh | :787 | :235 | ts:147, event `tokenRefreshed` / rs:140+dispatch; ios:751, java:613ff | partial (Rust never fed) | N | core |
| register / unregister (installation-ID mode) | :736, :745 | :184, :195 | none | missing | N | secondary |
| onRegistered / onUnregistered | :797, :810 | :203, :211 | none | missing | N | secondary |
| isAutoInitEnabled / setAutoInitEnabled | :836, :843 | :141, :325 | none | missing | N | secondary |
| requestPermission(options) | :826 (8 iOS flags: alert, announcement, badge, carPlay, criticalAlert, provisional, sound, providesAppNotificationSettings) | :263 (same 8) | ts:83 / rs:54; no options; ios:268 fixed alert+sound+badge; java:772 never prompts (bug M1) | broken | N (or NSH Notifications) | core |
| hasPermission / getNotificationSettings | :926 (-1,0,1,2,3) | :246 (12 fields) | ts:76 / rs:50 → 4 strings; provisional, ephemeral collapse to granted (ios:263); no per-setting detail | partial | N | core |
| AuthorizationStatus etc. statics | statics.ts | types.dart | own 4-value union | partial | P | secondary |
| registerDeviceForRemoteMessages / unregister… / isDeviceRegistered… | :880, :895, :888 | (implicit) | none in API; only the example AppDelegate registers (host-ios main.swift) | missing | N | core |
| getAPNSToken / setAPNSToken | :905, :914 | :175 (get) | Swift-only `setAPNSToken` ios:94, not callable from app code | missing | N | core |
| onMessage | :755 | :56 | ts:146 / rs:140; payload subset (section 2) | partial | N | core |
| setBackgroundMessageHandler / onBackgroundMessage | :970 | :136 | none. iOS host completes `.newData` at once (main.swift); Android persists up to 100 events and replays on `appLoaded` (java:680-727), no headless run | missing | N | core |
| getInitialNotification / getInitialMessage | :851 | :157 | none; only `press` {id} | missing | N | core |
| onNotificationOpenedApp / onMessageOpenedApp | :769 | :120 | `press` {id} only, no RemoteMessage | partial | N | core |
| setForegroundNotificationPresentationOptions | firebase.json `messaging_ios_foreground_presentation_options` (RNFBMessaging+UNUserNotificationCenter.m:87) | :362 | hard-coded badge+sound+list+banner ios:728; Android always posts java:645-653 | missing | N | core |
| subscribeToTopic / unsubscribeFromTopic | :999, :1006 | :378, :384 | ts:131/138, rs:116/128, ios:330, java:321; no topic-name regex (FF `^[a-zA-Z0-9-_.~%]{1,900}$`) | partial | N (server IID API otherwise) | core |
| onDeletedMessages | :936 | – | svc:22 logs only | missing | N | secondary |
| onMessageSent / onSendError / sendMessage | :943, :957, :991 | – (removed) | svc:18 logs error only; no send | missing | N | niche (upstream XMPP shut down; RNFB still exposes) |
| setDeliveryMetricsExportToBigQuery + getter | :1044, :1013 | :334 | none | missing | N | secondary |
| isNotificationDelegationEnabled / set… | :1020, :1027 | – | none | missing | N (Android) | niche |
| getDidOpenSettingsForNotification / setOpenSettingsForNotificationsHandler | :859, :981 | (providesAppNotificationSettings) | none | missing | N (iOS) | niche |
| getIsHeadless | :866 | – | none | missing | N | niche |
| Default channel id / color / icon config | android/src/main/AndroidManifest.xml meta-data, plugin setupFirebaseNotifationIcon.ts | app manifest | fixed channel `dev.nsh.firebase.notifications` (java:53, native manifest:20) | partial | N | secondary |
| createNotificationChannel | neither (notifee / flutter_local_notifications) | neither | none | missing | N (JNI) | secondary |
| Web push (getToken with vapidKey, onMessage, SW) | stub | firebase_messaging_web | none; on web everything is `core/unavailable` | missing | no SDK needed; web only (FCM registration REST + PushManager + service worker, needs NSH web host to serve a SW: UNVERIFIED) | secondary |
| macOS messaging | yes | yes (macos/Package.swift) | Package.swift:6-8 declares iOS only; no macOS host | missing | N | core |
| show / close / setBadge (ours only) | – | – | ts:98/117/124. Duplicates NSH core `Notifications`, which already works on all targets | extra | – | – |

## 2. Payload matrix (RemoteMessage)

| Field | RNFB/FF | iOS (ios:625-663) | Android (java:626-643) | TSX type (ts:26) |
|---|---|---|---|---|
| messageId | y | y | y | y |
| data | string map | values untyped (Any) | strings | Record<string,string> |
| notification.title/body | y | y, key OMITTED when none | y, explicit null | non-optional `… \| null` (iOS yields undefined) |
| sentTime (ms) | y | y | y | y |
| messageType, collapseKey, from, to | y | y | MISSING | optional |
| ttl, priority, originalPriority | y (Android) | – | MISSING | MISSING |
| contentAvailable, mutableContent, category, threadId, fcmOptions | y | MISSING | – | MISSING |
| notification.{title,body}Loc{Key,Args}, ios{subtitle,badge,sound}, android{channelId,color,icon,imageUrl,link,count,clickAction,priority,ticker,visibility,sound,tag}, web, image | y | MISSING | MISSING | MISSING |
| actionIdentifier, senderId (FF) | y | MISSING | MISSING | MISSING |

## 3. Host call trace

All calls: TSX → `host.call(name, args ?? null)` (tsx/core/tier.ts:16), no timeout option, so NSH's 30 s default applies (nsh:crates/nsh-js/src/host_channel.rs:248-258). Native failures carry a string only (NshHostReply.reject), so every native error becomes ERR_NSH_HOST_ERROR → `core/host-error` (tsx/core/error.ts:25; crates/nsh-firebase-core/src/error.rs:28). No `messaging/*` codes exist.

| Host name | Args TSX = Rust | iOS reads / replies | Android reads / replies | Verdict |
|---|---|---|---|---|
| messaging.token | null | gcmSenderID → {token}; reject string | {token}; reject | ok; 30 s timeout offline |
| messaging.permission | null | {permission: default,granted,denied} | same | ok, lossy |
| messaging.requestPermission | null | {permission}; on error replies "unavailable" and hides the error | {permission}, no prompt | Android broken (M1); both time out while prompt is open (M2) |
| messaging.show | {id,title,body,silent} | needs id,title,body strings → {shown} | missing → ""; bare boolean | shape differs; tolerated by ts:113, rs:90 |
| messaging.close | {id} | null | TRUE | ok |
| messaging.setBadge | {count} | null / error string | TRUE but only stores a pref used by the next local notification (java:201, 844) | Android claims success without a badge |
| messaging.subscribe / unsubscribe | {topic} | {topic} | TRUE | ok |
| event message | – | section 2 | section 2 | partial |
| event tokenRefreshed | – | {token}, "" when SDK passes nil (ios:754) | {token} | iOS bug M7 |
| event press | – | {id: UNNotificationRequest.identifier} (ios:735) | {id: PRESS_EXTRA or google.message_id} (java:661-664) | id means different things |
| inAppMessaging.*, appDistribution.* | – | – | – | no handlers |

Swift handler names list (ios:25-61) and Java list (java:142-164) are identical.

## 4. in-app-messaging

| API | RNFB | FlutterFire | Ours | N/P | Prio |
|---|---|---|---|---|---|
| getInAppMessaging | rn in-app-messaging/lib/index.ts:103 | instance | missing | N | secondary |
| isMessagesDisplaySuppressed / setMessagesDisplaySuppressed | :110, :120 | setMessagesSuppressed :70 | missing | N | secondary |
| isAutomaticDataCollectionEnabled / set… | :130, :144 | :75 | missing | N | secondary |
| triggerEvent | :154 | :61 | missing | N | secondary |
| onMessageClicked / Impression / Dismissed / DisplayError | – | :88 / :93 / :101 / :106 | missing | N | secondary |
| setCustomDisplayEnabled, onMessageDisplay + InAppMessage.{impress,click,dismiss,reportError} | – | :123, :132; in_app_message.dart | missing | N | niche |

SDK scope: iOS and Android only (RNFB RNFBFiamHelper.m gates Mac Catalyst out; FlutterFire ships only ios/ and android/). macOS, Linux, Windows, web: RNFB's fallback module resolves silently (lib/web/RNFBFiamModule.ts); ours must return `core/unavailable` by AGENTS.md. FIAM renders its own UIKit/Activity UI over the app; the SDK reads campaigns from a private REST endpoint, so a pure implementation is not a supported route.

## 5. app-distribution

| API | RNFB (iOS only) | FlutterFire | Ours | N/P | Prio |
|---|---|---|---|---|---|
| isTesterSignedIn | lib/index.ts:95 | none | missing | N | niche |
| signInTester | :99 (code tester-sign-in-error) | none | missing; a browser flow exceeds the 30 s host timeout | N | niche |
| signOutTester | :107 | none | missing | N | niche |
| checkForUpdate → {displayVersion, buildVersion, releaseNotes, downloadURL, isExpired} | :103 (codes check-update-error, checkupdate-null) | none | missing | N | niche |

RNFB rejects on Android ("platform-unsupported"). The Android SDK (firebase-appdistribution, beta) would exceed parity; it must never go in a Play build.

## 6. Bugs

Given bugs, confirmed:
- K1 iOS setConsent ignores strings: ios:356 `as? Bool`; TSX/Rust send "granted"/"denied" (tsx/analytics/client.ts:134, crates/nsh-firebase-analytics/src/client.rs:270). Replies {set:0}.
- K2 setUserProperty sends {key,value} (client.ts:122, client.rs:252); iOS ios:162 and Android java:221 read `name`. Also non-string values become nil / "".
- K3 iOS logScreenView reads `name`/`class` (ios:170-171); wire is screenName/screenClass. The iOS mini-app sends name/class (examples/host-ios/mini-app/App.tsx), which hides it.
- K4 = M1 below.
- K5 HTTP metric: ios:386-387, java:344-345 start+stop back to back after the request; duration is ~0.
- K6 Android App Check installs only DebugAppCheckProviderFactory (java:537-541); with debug=false no factory is installed.
- K7 setDebugViewEnabled posted (client.ts:143, client.rs:281), no native handler.
- K8 no real HostChannel for Rust. NSH 0.9 exposes `host_call`/`host_post`/`on_host_event` (nsh:crates/nsh-core/src/element/ambient.rs:1345,1398,1415), but `host_call` awaits an Rc-based `Answer` (nsh:element/task.rs:978), so it is !Send while our HostCallFuture requires Send (host.rs:7). Needs a bridge or a relaxed bound.

New:
- M1 Android requestPermission: register() stores getApplicationContext() (java:140); activity() walks ContextWrapper from it (java:773, 907) and returns null, so it answers the current state with no prompt. Use the NshView's context or `nsh::presenting_activity`.
- M2 requestPermission (and token while offline) run under NSH's 30 s host-call timeout; a user who takes longer gets core/timeout although the prompt is still open. Both platforms, TSX and Rust. tier.call needs a per-call timeout (0).
- M3 iOS cold-start tap: the UNUserNotificationCenter delegate is set in configure() called from HostController.viewDidLoad (after didFinishLaunching, in a scene), and connectionOptions.notificationResponse is ignored. Apple requires the delegate before launch finishes, so the press that starts the app is likely lost. docs/migration-rnfirebase.md:150 claims it is buffered. (device behaviour UNVERIFIED; NSH's own delegate may catch it in some hosts.)
- M4 iOS events before registerHandlers: `sendEvent?` is nil and the event is dropped (ios:680, 685, 756); Android queues. 
- M5 Foreground notifications always show: ios:728 always [.badge,.sound,.list,.banner]; java:645-653 always posts. RNFB and FlutterFire show nothing in front by default. No opt-out.
- M6 press carries no message payload, and its id is the APNs request identifier on iOS vs data.id / FCM message id on Android.
- M7 iOS emits tokenRefreshed with token "" when FCM passes nil (ios:754); FlutterFire drops it.
- M8 iOS didReceive emits press for every action identifier, including dismiss, and for notifications NSH itself showed (ios:731-736): RNFB filters to UNNotificationDefaultActionIdentifier and gcm.message_id; NSH's app listener then also gets it.
- M9 Background delivery is not awaited: iOS host calls completionHandler(.newData) immediately, so work in the JS listener can be suspended; Android service returns at once.
- M10 onSendError / onDeletedMessages never reach the app (svc:17-25).
- M11 The message `notification` key is absent on iOS but null on Android; TSX types it as never undefined.
- M12 Android payload drops collapseKey, from, to, messageType, ttl, priority (java:629-639).
- M13 No platform asks for APNs registration from library code; token() on a host that forgets `registerForRemoteNotifications` fails with a generic host-error.
- M14 Android setBadge resolves TRUE but sets nothing visible (java:201-206): violates "never fakes an answer".
- M15 native/android minSdk 28 (build.gradle:10), but `nsh package` refuses libraries with a minimum above 26 (nsh:website/docs/packaging.md "minimum API level above 26"). The AAR cannot be packaged as is. It also references com.longbridge.nsh.NshView at compile time.
- M16 POST_NOTIFICATIONS is absent from native/android's manifest; `nsh package` declares it only when the app grants `"notifications": true` (nsh:crates/nsh-cli/src/android.rs:1082). examples/demo/nsh.json grants only network and host, so a packaged Android 13+ demo reads denied forever.
- M17 NshFirebase.init falls back to baked-in fake demo options when google-services.json is missing (java:100): a misconfigured real app silently talks to project demo-nsh.
- M18 Unmapped NSH codes (ERR_NSH_QUOTA_EXCEEDED, TypeError for bad names) become core/network in both languages (error.ts:42, error.rs:31).
- M19 Rust `Messaging::dispatch` has no caller, so Rust `on()` with a native host returns Ok and never fires.
- M20 examples/host-android manifest exports DebugPushReceiver with no permission: any app on the device can inject messages. Debug host only.

Linux / Windows / web: messaging calls return core/unavailable without touching the host; no panic path found by reading (EventBus lock `expect` only after a listener panics). `Messaging.on` THROWS in the pure tier (ts:156), synchronously: an app that forgets try/catch fails its render on Linux, Windows, macOS and web. The demo wraps it (examples/demo/src/screens/messaging.tsx:12). Given "must not crash", change to a rejected/observable state or an `isSupported()` guard.

## 7. Recommended route

1. New Rust nshm crate (native module, target-gated) instead of `host.*` handlers, so `nsh add` puts it into every packaged app. Keep the `FirebaseHost` trait as the seam; implement it over native module functions.
2. iOS: depend on `nsh-extra` `push` + Firebase iOS xcframeworks through nsh-native-deps / build.rs. `push::on_event(Token)` → `FIRMessaging.setAPNSToken(bytes)`; `Background` → handler + BackgroundCompletion; `Press` → initialMessage / onNotificationOpenedApp; `set_foreground_presentation` → presentation options. Set FirebaseAppDelegateProxyEnabled=false. linkerArgs `-ObjC` (nsh:website/docs/nshm.md "ios.linkerArgs").
3. Android: Maven closure through `nsh-native-deps android add --crate` (NSH 0.9 documents firebase-messaging 26.0.1 as its example); FirebaseMessagingService subclass in a prebuilt jar declared by `[package.metadata.nsh.android] application`; register a `PushProvider`. FirebaseApp init from options passed by the app or android/res/values. Headless background delivery while the process has no activity needs research: NSH documents none (UNVERIFIED).
4. macOS: nsh-extra push is iOS/Android only and nsh-platform-macos has no application-event hook, so use the Firebase SDK's own NSApplication delegate proxy or a class_addMethod shim, plus `com.apple.developer.aps-environment`. Notification presses come through nsh-platform-apple's set_foreign_handler. An unbundled process (no bundle id) must never touch UNUserNotificationCenter: the framework ends the process (nsh:crates/nsh-platform-apple/src/notifications.rs:6-9). Our Swift code has no such guard.
5. Linux, Windows: keep core/unavailable; add isSupported(). FCM has no public client protocol there.
6. FIAM and App Distribution: iOS (+ Android FIAM) SDK products in the same crate behind Cargo features; resource bundles of static frameworks must be carried (UNVERIFIED with nsh package).

## 8. CI coverage

ci.yml host-ios and host-android jobs only compile (xcodebuild build, gradle assembleDebug). No job runs the native handlers; messaging tests use stub hosts (examples/tsx-app/tests/messaging.test.tsx, crates/nsh-firebase-messaging/tests/messaging.rs), so no mismatch above can fail CI.
