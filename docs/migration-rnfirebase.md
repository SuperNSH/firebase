# Moving from React Native Firebase

Most React Native Firebase code moves over by changing the imports. The TSX package exports React Native Firebase's modular names (`getAuth`, `signInWithEmailAndPassword`, `getFirestore`, `onSnapshot`, `getMessaging`, `getToken` and the rest) with the same arguments and the same `product/code` error codes. The Rust crates have the same names in snake case. Each page in [status/](status) has a table of every name React Native Firebase exports for that product and whether it is here; CI fails when a name has no row.

## Imports

| React Native Firebase | nsh-firebase TSX | Rust crate |
|---|---|---|
| `@react-native-firebase/app` | `nsh-firebase/core` | `nsh-firebase-core` |
| `@react-native-firebase/auth` | `nsh-firebase/auth` | `nsh-firebase-auth` |
| `@react-native-firebase/firestore` | `nsh-firebase/firestore` | `nsh-firebase-firestore` |
| `@react-native-firebase/database` | `nsh-firebase/database` | `nsh-firebase-database` |
| `@react-native-firebase/storage` | `nsh-firebase/storage` | `nsh-firebase-storage` |
| `@react-native-firebase/functions` | `nsh-firebase/functions` | `nsh-firebase-functions` |
| `@react-native-firebase/ai`, `/vertexai` | `nsh-firebase/ai`, `nsh-firebase/vertexai` | `nsh-firebase-ai` |
| `@react-native-firebase/installations` | `nsh-firebase/installations` | `nsh-firebase-installations` |
| `@react-native-firebase/remote-config` | `nsh-firebase/remote-config` | `nsh-firebase-remote-config` |
| `@react-native-firebase/app-check` | `nsh-firebase/app-check` | `nsh-firebase-app-check` |
| `@react-native-firebase/analytics` | `nsh-firebase/analytics` | `nsh-firebase-analytics` |
| `@react-native-firebase/perf` | `nsh-firebase/perf` | `nsh-firebase-perf` |
| `@react-native-firebase/messaging` | `nsh-firebase/messaging` | `nsh-firebase-messaging` |
| `@react-native-firebase/crashlytics` | `nsh-firebase/crashlytics` | `nsh-firebase-crashlytics` |
| `@react-native-firebase/in-app-messaging` | `nsh-firebase/in-app-messaging` | `nsh-firebase-in-app-messaging` |
| `@react-native-firebase/app-distribution` | `nsh-firebase/app-distribution` | `nsh-firebase-app-distribution` |
| `@react-native-firebase/phone-number-verification` | `nsh-firebase/phone-number-verification` | `nsh-firebase-phone-number-verification` |
| FlutterFire's `firebase_data_connect` | `nsh-firebase/data-connect` | `nsh-firebase-data-connect` |

## What works differently

- **Native setup.** There is no Expo config plugin and no Gradle or CocoaPods step in the app. `nsh-firebase setup` reads the same `google-services.json`, `GoogleService-Info.plist` and `firebase.json` keys and writes them into `nsh.json` and Android resources; see [setup.md](setup.md).
- **Two packages.** The SDK products live in `nsh-firebase-native`, which the app joins once with `useNative(FirebaseNative)`. Without it, products that have a pure client use it, and the others fail with `core/unavailable`.
- **Firestore, Functions, Realtime Database, Storage and Auth never use the SDK.** They speak Google's REST and socket protocols on every platform, so they also run on desktop and the web. Each needs a network grant in `nsh.json`.
- **Tokens.** Every product takes the signed-in user's ID token and the App Check token from the app. Nothing is wired by hand.
- **Codes.** Product failures keep React Native Firebase's codes, such as `auth/wrong-password` and `firestore/permission-denied`. Transport failures use the core codes: `core/network`, `core/timeout`, `core/cancelled`, `core/access-denied` for a host the app did not grant, and `core/unavailable` for a product the platform does not have.
- **Messaging.** `setBackgroundMessageHandler` runs on iOS. On Android it runs only while the process is alive; a message that arrives while it is dead is delivered at the next start. `getIsHeadless` is always false. `sendMessage` fails with `core/unavailable`, since Google shut that service down.
- **Popup and redirect sign-in** run the same flow: a popup through the page host on the web, a browser session through the native module elsewhere. `getRedirectResult` always resolves null.
- **Smaller differences** are in the Note column of each status page: for example, App Distribution's `checkForUpdate` resolves null when there is no newer release where React Native Firebase rejects, Phone Number Verification times are milliseconds, In-App Messaging's flags are promises, and `getAI` takes no `appCheck` or `auth` argument.

## Not here

React Native Firebase's bridge internals (`metaGetAll`, `jsonGetAll`, `preferences*`, `setReactNativeAsyncStorage`), `getUtils` (its functions are exported directly), `registerVersion`, Analytics' `settings` (it configures gtag.js) and the Realtime Database's `forceLongPolling`. Each has an `excluded` row with its reason in [status/](status).
