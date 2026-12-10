# Inventory: app/core, auth, phone-number-verification

Read-only inventory, 2026-12-11. Repo at 73c7b44. References: RNFB packages 27.1.0, FlutterFire firebase_auth 7.0.1. NSH: use the nsh checkout at tag v0.9.0 (`git show v0.9.0:path`; its worktree HEAD has diverged: 98 commits past the tag's base, without the release commit). nsh-upstream is v0.8.0+15 and is the wrong version. Short paths: tsx/<x>/..., crates/nsh-firebase-<x>/src/.... Nothing was built or run. REST endpoint routes come from knowledge of Identity Toolkit, not from a live call; treat as unverified until an emulator test exists.

## 1. Summary

- Auth has 7 calls, all REST, and works only against the emulator (bugs A1, A2).
- Of about 100 auth APIs in the references, we have the 5 basic sign-ins, sign-out, refresh and a user signal. Everything else is missing.
- Nearly all of auth (including TOTP MFA, email link, link/unlink, profile, tenants, Apple revoke) is plain REST, so it works the same on iOS, Android, macOS, Linux, Windows and web. FlutterFire itself leaves 11 of these unimplemented on Windows (firebase_auth_plugin.cpp:495-947, 1294-1311) and refuses phone and providers on macOS (FLTFirebaseAuthPlugin.swift:623,957,1141); REST beats it there.
- Platform code is needed only for: SMS app verification on iOS/Android, native Apple/Google sheets, a browser auth session, secure token storage, and all of phone-number-verification (Android only).
- Recommendation: REST owns the session in every tier. Do not add FirebaseAuth as a second session, except as a phone verifier (it yields a verificationId and code, exchanged over REST).

## 2. app/core

| API | RNFB 27.1 | FlutterFire auth 7.0.1 / core | Ours (TSX + Rust) | Status | Route on every target | Notes |
|---|---|---|---|---|---|---|
| initializeApp(options, name/config) | app/lib/modular.ts:92 | firebase.dart:46 | app.ts:22, app.rs:26 | partial | pure | Re-init with different options silently returns the old app; no config object; no default init from google-services/plist |
| getApp(name) | modular.ts:104 | firebase.dart:91 | app.ts:32, app.rs:44 | ok | pure |  |
| getApps() | modular.ts:74 | Firebase.apps :27 | missing | missing | pure | registry is private |
| deleteApp / app.delete | modular.ts:36 | firebase_app.dart:29 | missing | missing | pure | must dispose services, listeners, timers (FF registerService :91) |
| automaticDataCollectionEnabled get/set | types/app.ts | firebase_app.dart:53,60 | missing | missing | pure flag + SDK flag | Analytics/Crashlytics/Perf/Messaging must read it |
| automaticResourceManagement | types | firebase_app.dart:66 | missing | missing | no-op off Android |  |
| FirebaseOptions: apiKey, appId, projectId, databaseURL, storageBucket | yes | yes | options.ts:14, options.rs:33 | partial | pure | parser spells databaseUrl (C2) |
| options: messagingSenderId, authDomain, measurementId, iosClientId/androidClientId, iosBundleId, appGroupId, deepLinkURLScheme, trackingId, recaptchaSiteKey | most | firebase_options.dart:117-185 | missing | missing | pure | authDomain + clientId block federated and phone |
| per-platform options / flutterfire DefaultFirebaseOptions | - | DefaultFirebaseOptions codegen | optionsFromConfig / from_config | partial | pure | one flat object, no platform switch |
| setLogLevel | modular.ts:112 | - | missing | missing | pure | niche |
| onLog | modular.ts:64 | - | missing | missing | pure | niche (RNFB: AI only) |
| registerVersion | throws | - | - | n/a | n/a | RNFB web-only stub |
| setReactNativeAsyncStorage | modular.ts:123 | - | KeyValueStore ctor arg on Auth, AppCheck, Installations | ok | pure | equivalent |
| SDK_VERSION | yes | - | missing | missing | pure | niche |
| metaGetAll / jsonGetAll / preferences* | modular.ts:133-181 | - | missing | missing | RN-specific | niche, skip recommended |
| getUtils().isRunningInTestLab / playServicesAvailability / promptForPlayServices ... | types/app.ts Utils | - | missing | missing | Android SDK only | niche; phone auth and FCM need playServicesAvailability |
| FilePath constants | types | - | missing | missing | NSH process.dataDir | niche |
| Emulator switches | per product | per product | options.emulator auth/database/storage only | partial | pure | no firestore/functions here; no runtime connectAuthEmulator; no 10.0.2.2 remap on Android |
| NativeFirebaseError code/message/nativeErrorCode/customData | yes | FirebaseException plugin/code | FirebaseError code + nativeCode | partial | pure | native SDK code lost (C5) |

## 3. auth

### 3.1 Instance, state, persistence

| API | RNFB 27.1 | FlutterFire auth 7.0.1 / core | Ours (TSX + Rust) | Status | Route on every target | Notes |
|---|---|---|---|---|---|---|
| getAuth(app) / instanceFor | yes | FirebaseAuth.instance | new Auth(app), Auth::new | partial | pure | every `new Auth(app)` is a separate session; two instances on one app fight over one store key |
| initializeAuth(deps) | yes (deps ignored) | - | - | missing | pure |  |
| connectAuthEmulator | yes | useAuthEmulator | options.emulator.auth | partial | pure | options only, not at run time |
| emulatorConfig | yes | - | - | missing | pure |  |
| currentUser | yes | yes | currentUser / user() | ok | pure | reactive signal |
| authStateReady | yes | - | authStateReady | ok | pure | Rust: state_ready() bool |
| onAuthStateChanged / authStateChanges | yes | yes | signal | partial | pure | signal only; also fires on token refresh because tokens live in the user record, so uid-only listeners over-fire |
| onIdTokenChanged / idTokenChanges | yes | yes | signal | partial | pure | not separable from above |
| userChanges / onUserChanged | auth().onUserChanged | yes | - | missing | pure |  |
| beforeAuthStateChanged | yes | - | - | missing | pure |  |
| updateCurrentUser | yes | - | - | missing | pure |  |
| signOut | yes | yes | yes | partial | pure | races with refresh (A4) |
| setLanguageCode / languageCode | yes | yes | - | missing | pure (X-Firebase-Locale header) |  |
| useDeviceLanguage | throws | - | - | missing | pure | read platform locale |
| tenantId get/set | yes | yes | - | missing | pure (tenantId body field) | adopt must reject tenant-id-mismatch |
| customAuthDomain / getCustomAuthDomain | yes | yes | - | missing | pure | needs options.authDomain |
| setPersistence LOCAL/SESSION/NONE | throws | web only | KeyValueStore | partial | pure | ctor store: StorageStore or MemoryStore |
| secure persistence | SDK keychain (iOS) / SharedPreferences (Android) | same | StorageStore / EngineStore | partial | nsh-secure-storage sibling | refresh token is plaintext in Storage (store.ts:40) |
| useUserAccessGroup / setSettings(userAccessGroup, migrateCurrentUser) | iOS | iOS/macOS | - | missing | Keychain access group only; no FIRAuth needed if session is REST | niche |
| settings.appVerificationDisabledForTesting | yes | setSettings | - | missing | REST: sendVerificationCode without verifier on test numbers |  |
| settings.forceRecaptchaFlowForTesting | Android | setSettings | - | missing | Android SDK | niche |
| settings.setAutoRetrievedSmsCodeForPhoneNumber | Android | setSettings | - | missing | Android SDK | niche |
| initializeRecaptchaConfig | - | yes | - | missing | SDK (reCAPTCHA Enterprise) | niche |
| validatePassword / password policy | yes | yes | - | missing | pure: GET v2/passwordPolicy | RNFB passwordPolicyApi.ts does it over fetch |

### 3.2 Sign-in and email actions

| API | RNFB 27.1 | FlutterFire auth 7.0.1 / core | Ours (TSX + Rust) | Status | Route on every target | Notes |
|---|---|---|---|---|---|---|
| createUserWithEmailAndPassword | yes | yes | yes | broken | pure: accounts:signUp | works on emulator, not in production (A1) |
| signInWithEmailAndPassword | yes | yes | yes | broken | pure: accounts:signInWithPassword | A1; mfaPendingCredential reply becomes auth/invalid-response |
| signInAnonymously | yes | yes | yes | broken | pure: accounts:signUp | A1; always creates a new account, references return the existing anonymous user |
| signInWithCustomToken | yes | yes | yes | broken | pure: accounts:signInWithCustomToken | A1 |
| signInWithCredential(password) | yes | yes | yes | broken | pure | A1 |
| signInWithCredential(OAuth: google/apple/facebook/github/twitter/microsoft/yahoo/oidc/saml) | yes | yes | Credential id-token | broken | pure: accounts:signInWithIdp | A2: posts to nonexistent accounts:verifyCustomToken |
| signInWithCredential(phone) | yes | yes | - | missing | pure: accounts:signInWithPhoneNumber |  |
| signInWithCredential(playgames) | - | yes | - | missing | REST signInWithIdp with serverAuthCode; Google Play Games SDK to obtain it | niche |
| signInWithCredential(gamecenter) | - | yes | - | missing | REST accounts:signInWithGameCenter; GameKit signature | niche |
| sendSignInLinkToEmail | yes | yes | - | missing | pure: accounts:sendOobCode EMAIL_SIGNIN |  |
| isSignInWithEmailLink | yes | yes | - | missing | pure URL parse |  |
| signInWithEmailLink | yes | yes | - | missing | pure: accounts:signInWithEmailLink | incoming link via NSH UrlScheme / nsh-deep-links |
| sendPasswordResetEmail | yes | yes | - | missing | pure: sendOobCode PASSWORD_RESET |  |
| verifyPasswordResetCode / confirmPasswordReset | yes | yes | - | missing | pure: accounts:resetPassword | FF Windows: unimplemented |
| applyActionCode | yes | yes | - | missing | pure: accounts:update {oobCode} | FF Windows: unimplemented |
| checkActionCode | yes | yes | - | missing | pure: accounts:resetPassword without password |  |
| parseActionCodeURL / ActionCodeURL | yes | - | - | missing | pure |  |
| fetchSignInMethodsForEmail | yes | removed from public dart API (still in pigeon) | - | missing | pure: accounts:createAuthUri | empty under email-enumeration protection |
| signInWithPopup / signInWithProvider / signInWithRedirect | yes | yes | - | missing | auth session + authDomain handler, or provider token + signInWithIdp | no Firebase SDK strictly required; see section 4 |
| getRedirectResult | throws | web | - | missing | web only | niche |
| signInWithPhoneNumber | yes | web | - | missing | SDK on iOS/Android; reCAPTCHA page elsewhere | see section 5 |
| verifyPhoneNumber (codeSent, autoVerified, timeout, forceResend) | yes | yes | - | missing | as above; auto-retrieval Android SDK only |  |
| ConfirmationResult.confirm | yes | yes | - | missing | pure: signInWithPhoneNumber {sessionInfo, code} |  |
| revokeToken / revokeTokenWithAuthorizationCode (Apple) | iOS | Apple | - | missing | pure: v2/accounts:revokeToken | App Store account-deletion rule |
| revokeAccessToken | throws | Android | - | missing | pure: same endpoint | niche |
| getAdditionalUserInfo / UserCredential | yes | yes | - | missing | pure (isNewUser, rawUserInfo, providerId) | ours returns AuthUser only: no isNewUser, providerId, operationType, credential |

### 3.3 User

| API | RNFB 27.1 | FlutterFire auth 7.0.1 / core | Ours (TSX + Rust) | Status | Route on every target | Notes |
|---|---|---|---|---|---|---|
| uid, email, isAnonymous | yes | yes | AuthUser | ok | pure | email is stale after refresh |
| displayName, photoURL, phoneNumber, emailVerified, providerData, metadata, tenantId, multiFactor | yes | yes | - | missing | pure: accounts:lookup |  |
| refreshToken | throws | yes | AuthUser.refreshToken | ok | pure |  |
| getIdToken(forceRefresh) | yes | yes | refreshNow + user.idToken | partial | pure | caller must poll refreshDue(); concurrent refreshNow() throws auth/refresh-in-progress instead of sharing |
| automatic token refresh | SDK | SDK | - | missing | pure timer |  |
| getIdTokenResult (claims, times, signInProvider, secondFactor) | yes | yes | - | missing | pure JWT decode | only sub/user_id are decoded |
| reload | yes | yes | - | missing | pure: accounts:lookup |  |
| delete | yes | yes | - | missing | pure: accounts:delete |  |
| updateProfile / updateDisplayName / updatePhotoURL | yes | yes | - | missing | pure: accounts:update |  |
| updateEmail | yes | removed from dart User | - | missing | pure: accounts:update |  |
| updatePassword | yes | yes | - | missing | pure: accounts:update |  |
| updatePhoneNumber | yes | yes | - | missing | pure: signInWithPhoneNumber {idToken, operation UPDATE} |  |
| sendEmailVerification | yes | yes | - | missing | pure: sendOobCode VERIFY_EMAIL |  |
| verifyBeforeUpdateEmail | yes | yes | - | missing | pure: sendOobCode VERIFY_AND_CHANGE_EMAIL |  |
| linkWithCredential | yes | yes | - | missing | pure: signUp/signInWithIdp/signInWithPhoneNumber/emailLink with idToken |  |
| linkWithPopup/Redirect/Provider | yes | yes | - | missing | auth session + signInWithIdp idToken |  |
| linkWithPhoneNumber | throws | web | - | missing | pure once verifier exists | niche |
| unlink | yes | yes | - | missing | pure: accounts:update deleteProvider |  |
| reauthenticateWithCredential | yes | yes | - | missing | pure: sign in again, compare uid | needs user-mismatch, requires-recent-login codes |
| reauthenticateWithProvider/Popup/Redirect | yes | yes | - | missing | auth session |  |
| reauthenticateWithPhoneNumber | throws | - | - | missing | pure | niche |
| toJSON | yes | - | - | missing | pure | niche |

### 3.4 Multi-factor

| API | RNFB 27.1 | FlutterFire auth 7.0.1 / core | Ours (TSX + Rust) | Status | Route on every target | Notes |
|---|---|---|---|---|---|---|
| multiFactor(user).enrolledFactors | yes | getEnrolledFactors | - | missing | pure: lookup mfaInfo |  |
| getSession | yes | yes | - | missing | pure (idToken) |  |
| enroll(assertion, displayName) | yes | yes | - | missing | pure: v2 accounts/mfaEnrollment:finalize |  |
| unenroll | yes | yes | - | missing | pure: v2 mfaEnrollment:withdraw |  |
| getMultiFactorResolver(error), hints, session, resolveSignIn | yes | FirebaseAuthMultiFactorException.resolver | - | missing | pure: mfaPendingCredential + v2 mfaSignIn:start/finalize |  |
| PhoneMultiFactorGenerator.assertion | yes | getAssertion | - | missing | pure after a code; SMS send needs phone verifier |  |
| TotpMultiFactorGenerator.generateSecret / assertionForEnrollment / assertionForSignIn | yes | yes | - | missing | pure: mfaEnrollment:start totpEnrollmentInfo |  |
| TotpSecret.generateQrCodeUrl | yes | yes | - | missing | pure otpauth:// string |  |
| TotpSecret.openInOtpApp | yes | yes | - | missing | NSH openUrl | needs openUrl capability for otpauth |
| verifyPhoneNumberForMultiFactor / WithMultiFactorInfo | yes | verifyPhoneNumber(multiFactorSession) | - | missing | as phone auth |  |

### 3.5 Providers and credentials

| Provider / credential | RNFB | FlutterFire | Ours | Status | signInWithIdp postBody |
|---|---|---|---|---|---|
| EmailAuthProvider.credential / credentialWithLink | yes | yes | Credential password only | partial | n/a |
| PhoneAuthProvider.credential | yes | yes | - | missing | n/a |
| Google (idToken, accessToken) | yes | yes | - | missing | id_token / access_token, providerId=google.com |
| Apple (idToken, rawNonce, fullName) | yes | yes | - | missing | id_token, nonce, user={name}, providerId=apple.com |
| Facebook (accessToken; limited-login idToken + nonce) | yes | yes | - | missing | access_token or id_token+nonce, facebook.com |
| GitHub | yes | yes | - | missing | access_token, github.com |
| Twitter (token, secret) | yes | yes | - | missing | access_token, oauth_token_secret, twitter.com |
| Microsoft, Yahoo | OAuthProvider | yes | - | missing | handler flow only (requestUri + sessionId); token credentials rejected by server (unverified) |
| OAuthProvider / OIDC (scopes, customParameters, rawNonce) | yes | yes | - | missing | id_token, access_token, nonce, providerId=oidc.x |
| SAML | - | yes | - | missing | handler flow only |
| Game Center, Play Games | - | yes | - | missing | see sign-in table |
| ActionCodeSettings, ActionCodeInfo, OAuthCredential JSON | yes | yes | - | missing | pure |

## 4. Federated sign-in: route per target

| Target | Browser or sheet | Gap |
|---|---|---|
| iOS, macOS | ASWebAuthenticationSession; Sign in with Apple (AuthenticationServices) | NSH core dropped open_auth_session in favour of the nsh-oauth2 nshm (v0.9.0 website/docs/rust.md "Signing in on the web"). The sibling nsh-auth drives ASWebAuthenticationSession only through an embedding host, so it does not work in packaged apps either |
| Android | Custom Tabs; Credential Manager for Google | same |
| Windows, Linux | system browser + loopback or claimed scheme (nsh.json schemes, UrlScheme) | nsh-auth has loopback only in its example host |
| Web | popup/redirect needs a page bridge | nsh-auth documents that the web runtime openUrl loses the flow (docs/tsx-api.md:49-54) |

Two server routes: (a) get a provider token, then accounts:signInWithIdp; works for Google, Apple, Facebook, GitHub, X, OIDC. (b) authDomain /__/auth/handler with a session id, then signInWithIdp with requestUri + sessionId; covers Microsoft, Yahoo, SAML. (b) must be checked: the handler validates the calling app (ibi/apn), unverified for desktop.

## 5. Phone auth: route per target

accounts:sendVerificationCode needs one proof: playIntegrityToken (Android), iosReceipt+iosSecret (silent APNs), or recaptchaToken. The auth emulator needs none, so the REST flow and confirm can be CI-tested.

| Target | Proof | Platform code |
|---|---|---|
| iOS | silent push, else reCAPTCHA session | FirebaseAuth PhoneAuthProvider, APNs entitlement, reversed client id URL scheme |
| Android | Play Integrity, else reCAPTCHA; SMS auto-retrieval | firebase-auth + an Activity |
| macOS, Linux, Windows | reCAPTCHA page in NSH WebView or the browser | none; NSH WebView exists on all, baseUrl is not supported on Windows (web-view-and-video.md), so use an https page |
| Web | reCAPTCHA in the page | JS bridge |

## 6. phone-number-verification (PNV)

| API | RNFB (Android only, lib/index.ts) | FlutterFire | Ours | Status | Route |
|---|---|---|---|---|---|
| getVerificationSupportInfo(simSlot?) | yes | - | - | missing | Android SDK only |
| getVerifiedPhoneNumber() | yes | - | - | missing | Android SDK only (needs foreground Activity + consent) |
| enableTestSession(token) | yes | - | - | missing | Android SDK only |
| getDigitalCredentialPayload(nonce) | yes | - | - | missing | Android SDK only |
| exchangeCredentialResponseForPhoneNumber(response) | yes | - | - | missing | Android SDK only |
| PnvErrorCode | yes | - | - | missing | constants |
| iOS, macOS, Linux, Windows, web | throws | - | - | n/a | reject core/unavailable |

## 7. Host-call trace

No product handler prevents Linux, Windows or web from working: host.call with no handler rejects with a code, and PureTier rejects with core/unavailable. One throw to guard: PureTier.post and Messaging.on throw synchronously (tier.ts:42, messaging/index.ts:156).

| Host call | TSX / Rust sends | iOS reads -> replies | Android reads -> replies | Verdict |
|---|---|---|---|---|
| (auth, core) | none | no handler | no handler | Auth is REST only; neither FirebaseAuth product (Package.swift:20-32) nor firebase-auth (build.gradle:21-31) is linked |
| messaging.token | null | -> {token} | -> {token} | ok |
| messaging.permission | null | -> {permission} | -> {permission} | ok |
| messaging.requestPermission | null | -> {permission} | application context, activity() always null -> current state | Android broken (java:140,773); 30 s default host.call timeout also rejects a slow prompt with core/timeout on iOS |
| messaging.show | id,title,body,silent | -> {shown}; body required string | -> bool | both parsed; iOS rejects missing body (swift:285), TSX does not validate it |
| messaging.close / setBadge | id / count | -> nil | -> true | ok; Android badge is only applied to the next notification (java:844) |
| messaging.subscribe / unsubscribe | topic | -> {topic} | -> true | ok (reply unused) |
| events press/message/tokenRefreshed | host.on | sends | sends, queued | Rust has no subscription: FirebaseHost has no on(); Messaging::dispatch must be fed by hand (messaging.rs:155) |
| analytics.logEvent | name, params | ok | ok; whole numbers become double (java:892) | ok |
| analytics.setUserProperty | {key,value} | reads name (swift:162) | reads name (java:221), str() drops non-strings | broken both |
| analytics.setUserId | {userId:null ok} | nil | "" instead of null (java:216) | Android cannot clear the id cleanly |
| analytics.logScreenView | {screenName,screenClass} | reads name/class (swift:170) | ok | iOS broken |
| analytics.setConsent | "granted"/"denied" | as? Bool (swift:356) | string | iOS ignores all; explicit nulls skipped on both |
| analytics.setDebugViewEnabled | {enabled} | no handler | no handler | post dropped silently |
| perf.startTrace / stopTrace | name / id | ok | ok | metrics and attributes never sent; probe uploads a real nsh_probe trace (perfmon.ts:123, perf.rs:288) |
| perf.recordHttpMetric | NetworkEvent | start+stop after the fact (swift:386) | same (java:344) | duration always ~0; SDK setters run before start |
| firestore.getDoc/setDoc/addDoc/deleteDoc/runQuery | path, data, merge / collectionPath / plan | ok | ok | shapes match; runs unauthenticated (A3) |
| remote-config.* | map / key | lastFetchStatus "no-fetch-yet" | same | TSX and Rust name it "no_fetch_yet" (types.ts:3, client.rs:19); native also emits throttled/unknown, outside the TSX union |
| remote-config.fetchAndActivate | null | activated = status != .error (true even when nothing changed) | activated = SDK boolean | platforms disagree |
| crashlytics.* | message/id/key,value/code,message,stack | ok | ok | iOS code as Int; stack only logged, not a stack trace (swift:580) |
| installations.getId / getToken | null | {id} / {token} | same | ok; getToken cannot force refresh |
| appCheck.getToken | {debug} | {token} | {token} | iOS sets the provider factory after FirebaseApp.configure (swift:599); Android debug provider only (java:537) |
| functions.call | {name,data} | {result} | {result} | auth provider, region and emulator settings ignored in the native branch (functions.ts:54-60); error code/details lost |

## 8. Bugs

| Id | Where | What |
|---|---|---|
| A1 (critical) | core/options.rs:71-76, options.ts:44-47, auth/wire.ts:16-22, wire.rs:19-33 | Auth cannot reach production. auth_base_url is null unless authUrl or an emulator is set, so normal options fail with core/unavailable. If a URL is set, both endpoints are built as base + "/identitytoolkit.googleapis.com/v1/..." and base + "/securetoken.googleapis.com/v1/token": the emulator layout. No single base works for the two real hosts. Fix: default identitytoolkit.googleapis.com and securetoken.googleapis.com, emulator prefix only under emulator. |
| A2 (critical) | auth/index.ts:86, auth.rs:196 | id-token credential posts to v1 accounts:verifyCustomToken, which is neither a v1 method nor able to accept an IdP token. No federated sign-in can work; docs/status/auth.md:134 admits stub-only. Use accounts:signInWithIdp. |
| A3 (critical) | Package.swift:20-32, build.gradle:20-31, functions.ts:54-60, firestore.ts:45 | Native-tier Firestore and Functions run in SDKs with no signed-in user: Auth is REST only and the native branch drops setAuthToken/withAuth. Any rule on request.auth denies. The pure paths get a token only if the app wires it: Firestore needs a copied token (firestore.ts:39), Functions and Storage a callback (functions.ts:34, storage.ts:44). Pick one session owner; simplest is REST for auth, firestore, functions, storage, database. |
| A4 | auth/index.ts:120-149, auth.rs:216-248 | refreshNow captures the user, awaits, then writes it back unconditionally. signOut() or a different sign-in during the await is undone: the signed-out user comes back, persisted. |
| A5 | auth/index.ts:37-40, 27-31 | restore() is async and overwrites currentUser; a sign-in that resolves first is replaced by the old stored session. A custom store that throws makes an unhandled rejection of ready. |
| A6 | auth/error.ts:27-33, error.rs:25 | USER_DISABLED on refresh keeps the dead session. Unmapped server codes become auth/request-failed: CREDENTIAL_TOO_OLD_LOGIN_AGAIN, FEDERATED_USER_ID_ALREADY_LINKED, INVALID_ID_TOKEN, EXPIRED_OOB_CODE, INVALID_OOB_CODE, INVALID_CODE, INVALID_SESSION_INFO, INVALID_PHONE_NUMBER, QUOTA_EXCEEDED, TENANT_ID_MISMATCH, PASSWORD_DOES_NOT_MEET_REQUIREMENTS, ADMIN_ONLY_OPERATION, SECOND_FACTOR_*; also Google's "API key not valid. Please pass a valid API key." (string from knowledge, not run). |
| A7 | auth/wire.ts:61-66 | A multi-factor account signs in with {mfaPendingCredential, mfaInfo} and no idToken; we report auth/invalid-response instead of auth/multi-factor-auth-required. |
| A8 | wire.rs:26, wire.ts:17 with NSH crates/nsh-engine/src/access.rs:37 | Secret leak. NSH's refusal text is "fetch POST <full URL> is not granted", our URL carries ?key=<apiKey>, and toFirebaseError / from_transport_message copy it into FirebaseError.message. Breaks the AGENTS.md rule. Send the key as X-Goog-Api-Key or scrub. |
| A9 | auth.rs:22,47; core app.rs:11 | Debug prints tokens, passwords and the API key: AuthUser and Credential derive Debug, FirebaseApp Debug prints options. |
| A10 | error.rs/error.ts STABLE_BY_NATIVE | Anything unknown becomes core/network: TypeError for an invalid host name, ERR_NSH_QUOTA_EXCEEDED, a JS TypeError thrown in our own code. |
| C1 | core/tier.ts:60 | Packaged apps never get the native tier. createTier asks host.available(), which NSH 0.9 makes true only for a web page host or an embedding app that registered handlers (platform_modules.rs host_available; docs/dev/embedding.md "HostBridge::available"). `nsh package` has no embedder, so on iOS, Android and macOS every native product is core/unavailable. The Swift/Java facades only run in examples/host-*. Route: a Rust nshm with #[native_module], AARs through [package.metadata.nsh.android], Apple SDKs through build.rs. |
| C2 | options.ts:108-109, options.rs:163-164 | from_config reads databaseUrl/authUrl, while the interface and Firebase's own web config say databaseURL. A pasted Firebase config silently loses its database URL. |
| C3 | core/host.rs:17-24 | No HostChannel implementation exists, and one over nsh_core host_call cannot compile: the trait wants a Send future, nsh_core Answer holds Rc<RefCell> (task.rs:978). Drop Send or marshal through spawn. The trait also has no on(event). |
| C4 | NshFirebase.java:63-71,99-100 | Missing or unreadable google-services.json silently initializes the fake demo-nsh project in the user's app. It also takes client[0] whatever the package name, and drops the database URL (java:123-131). |
| C5 | NshFirebase.swift:120, java reject(...) | Replies carry one string; all SDK failures arrive as core/host-error with the Firebase code gone. Needs a {code, message, details} envelope. |
| C6 | NshFirebase.swift:224-250,557,602 | Handlers other than messaging.token do not check FirebaseApp.app(); calling Crashlytics/Installations/AppCheck/Firestore before configure raises an Objective-C exception, which kills the app. (SDK behaviour from knowledge, not run.) |
| C7 | core/tier.ts:16 | host.call uses NSH's 30 s default deadline; interactive calls (permission prompt, future sign-in or phone consent) must pass timeout: 0. |
| C8 | app.ts:25-26, app.rs:32 | initializeApp with a known name and different options returns the first app without an error. |
| C9 | core/app.ts:9, app.rs:8 | app.events (EventBus) is never emitted to or read by any product: dead public API. |

## 9. Known bugs, confirmation

| Claim | Verdict | Where |
|---|---|---|
| iOS setConsent ignores strings | confirmed | NshFirebase.swift:356 vs analytics/client.ts:134 |
| setUserProperty key vs name | confirmed, iOS rejects, Android sets property "" | swift:162, java:221, client.ts:122, client.rs:252 |
| iOS logScreenView keys | confirmed | swift:170-171 |
| Android requestPermission finds no Activity | confirmed | java:140 stores getApplicationContext(); java:773,907 |
| HTTP metric start/stop after request | confirmed, both platforms | swift:386-387, java:344-345 |
| Android App Check debug only | confirmed; iOS likewise sets only the debug factory explicitly | java:537, swift:599 |
| setDebugViewEnabled no handler | confirmed on both | handlerNames swift:25-61, java:142-164 |
| No Rust HostChannel | confirmed, and impossible with the current Send bound | core/host.rs:17-24 |

## 10. Build order

1. Fix A1, C1, C2, A8 first; nothing else is reachable in a packaged app without them.
2. Auth REST rewrite: UserCredential, lookup, update, oob codes, email link, signInWithIdp, link/unlink, reauth, tenants, getIdToken with shared refresh, full error table, MFA TOTP. All emulator-testable in CI.
3. Give database, firestore, storage and functions one token provider from Auth.
4. Auth session + native Apple/Google, then phone verifier.
5. PNV on Android.
