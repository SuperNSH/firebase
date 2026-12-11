# auth

Firebase Auth over the Identity Toolkit and Secure Token REST APIs, in `crates/nsh-firebase-auth` and `tsx/auth`. The two share names, error codes, behavior and the stored session record.

## How it works

- **Endpoints.** Production options reach `identitytoolkit.googleapis.com` and `securetoken.googleapis.com`. The emulator setting redirects both. An app declares both hosts in its network capabilities.
- **Sessions.** The ID token refreshes five minutes before it expires. A failed refresh runs again after 30 seconds, then doubles up to 16 minutes. Concurrent refreshes share one request. A refresh that finishes after a sign-out changes nothing.
- **Lost sessions.** A disabled, deleted or expired account signs out.
- **Stores.** A store that fails or takes longer than 10 seconds never blocks a TSX sign-in; the session lasts until the app closes. The Rust `KeyValueStore` is synchronous.
- **Errors.** Messages name codes. They hold no token, password, key or server text. `contract/engine-vectors/auth/errors.json` lists every server code, and both languages are tested against it.
- **Second factors.** A sign-in that needs one fails with `auth/multi-factor-auth-required`. `getMultiFactorResolver(auth, error)` in TSX and `auth.multi_factor_resolver(&error)` in Rust return the resolver.
- **Phone.** `signInWithPhoneNumber` takes an `ApplicationVerifier`. `RecaptchaVerifier` with `RecaptchaView` shows the project's reCAPTCHA in a web view on iOS, Android, macOS and Linux. Windows needs `verifierUrl`, an https page that posts `{"type":"token","token":"…"}`. Without a verifier the native module sends the code.
- **Return values.** The `Auth` methods of 0.2.0 still return the user. The functions, and the new Rust methods, return a `UserCredential`. A Rust `AuthUser` is a snapshot: an operation returns the new one.

## Not verified against a server

The emulator does not serve these, so only stubbed tests cover them: TOTP, the password policy, token revocation, the reCAPTCHA Enterprise configuration, production endpoints, reCAPTCHA tokens, Game Center and Play Games credentials.

## react-native-firebase

| Name | Status | Note |
| --- | --- | --- |
| `ActionCodeOperation`, `FactorId`, `OperationType`, `ProviderId`, `SignInMethod`, `PhoneAuthState`, `SDK_VERSION` | done | constants |
| `ActionCodeURL`, `parseActionCodeURL` | done | Rust: `ActionCodeUrl`, `parse_action_code_url` |
| `AuthCredential`, `EmailAuthCredential`, `OAuthCredential`, `PhoneAuthCredential` | done | with JSON forms |
| `AppleAuthProvider`, `EmailAuthProvider`, `FacebookAuthProvider`, `GithubAuthProvider`, `GoogleAuthProvider`, `OAuthProvider`, `OIDCAuthProvider`, `PhoneAuthProvider`, `TwitterAuthProvider` | done | credentials from a token the app already holds |
| `PhoneMultiFactorGenerator`, `TotpMultiFactorGenerator`, `TotpSecret` | done | TOTP is stub-tested |
| `getAuth`, `initializeAuth`, `connectAuthEmulator`, `setPersistence` | done | Rust: `use_emulator`, `set_persistence` |
| `getCustomAuthDomain`, `setLanguageCode`, `useDeviceLanguage` | done | |
| `onAuthStateChanged`, `onIdTokenChanged`, `beforeAuthStateChanged`, `updateCurrentUser`, `signOut` | done | Rust callbacks are synchronous |
| `createUserWithEmailAndPassword`, `signInWithEmailAndPassword`, `signInAnonymously`, `signInWithCustomToken`, `signInWithCredential` | done | Rust: `modular` returns a `UserCredential` |
| `sendSignInLinkToEmail`, `isSignInWithEmailLink`, `signInWithEmailLink` | done | |
| `signInWithPhoneNumber`, `linkWithPhoneNumber`, `reauthenticateWithPhoneNumber`, `verifyPhoneNumber`, `updatePhoneNumber` | done | without a verifier, production needs the native module |
| `applyActionCode`, `checkActionCode`, `confirmPasswordReset`, `sendEmailVerification`, `sendPasswordResetEmail`, `verifyBeforeUpdateEmail`, `verifyPasswordResetCode` | done | |
| `linkWithCredential`, `reauthenticateWithCredential`, `unlink` | done | |
| `deleteUser`, `reload`, `updateEmail`, `updatePassword`, `updateProfile` | done | |
| `getIdToken`, `getIdTokenResult`, `getAdditionalUserInfo`, `fetchSignInMethodsForEmail` | done | |
| `multiFactor`, `getMultiFactorResolver` | done | |
| `validatePassword`, `revokeToken`, `revokeAccessToken` | done | stub-tested |
| `useUserAccessGroup` | done | a store without access groups rejects `core/unavailable`; no store here has them yet |
| `signInWithPopup`, `signInWithRedirect`, `linkWithPopup`, `linkWithRedirect`, `reauthenticateWithPopup`, `reauthenticateWithRedirect` | done | the page host's popup on the web, the native module's `auth-session` browser session elsewhere; without either, `core/unavailable`; a redirect runs the same flow, since a full-page redirect would restart the app |
| `getRedirectResult` | done | always empty: a redirect sign-in resolves where it was called |

## FlutterFire

| Name | Status | Note |
| --- | --- | --- |
| `userChanges` | done | `onUserChanged` |
| `customAuthDomain`, `tenantId`, `languageCode` | done | |
| `setSettings` | done | `auth.settings`: `appVerificationDisabledForTesting`, `forceRecaptchaFlowForTesting`, `setAutoRetrievedSmsCodeForPhoneNumber`; `userAccessGroup` is `useUserAccessGroup` |
| `updateDisplayName`, `updatePhotoURL` | done | `updateProfile` |
| `revokeTokenWithAuthorizationCode` | done | `revokeToken` |
| `initializeRecaptchaConfig` | done | fails with `auth/missing-recaptcha-token` when the project enforces Enterprise, whose tokens no module here can make |
| `MicrosoftAuthProvider`, `YahooAuthProvider`, `SAMLAuthProvider`, `PlayGamesAuthProvider`, `GameCenterAuthProvider` | done | credentials only; Microsoft and SAML need a provider sign-in |
| `signInWithProvider`, `linkWithProvider`, `reauthenticateWithProvider` | done | the page host's popup on the web, the native module's `auth-session` browser session elsewhere; without either, `core/unavailable` |
