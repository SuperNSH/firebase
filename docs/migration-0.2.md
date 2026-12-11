# Moving from 0.2.0

What changes for an app built against nsh-firebase 0.2.0. The 0.2.0 calls still work unless this page says otherwise.

## Grant the new hosts

In 0.2.0, Firestore and Functions went to the native host where there was one. Now they, and Installations and Remote Config off iOS and Android, talk to Google's services directly from the app, so NSH must let them out. Add the hosts of the products you use to `capabilities.network.hosts`; the full table is in [setup.md](setup.md#4-network-grants). Without a grant a call fails with `core/access-denied`.

| Product | New grant |
|---|---|
| Firestore | `firestore.googleapis.com` |
| Functions | `<region>-<project id>.cloudfunctions.net` or your custom domain |
| Realtime Database, signed in | `*.firebaseio.com` or `*.firebasedatabase.app`, as a wildcard |
| Installations | `firebaseinstallations.googleapis.com` |
| Remote Config | `firebaseinstallations.googleapis.com`, `firebaseremoteconfig.googleapis.com`, `firebaseremoteconfigrealtime.googleapis.com` |
| App Check debug exchange | `firebaseappcheck.googleapis.com` |
| Data Connect, AI | `firebasedataconnect.googleapis.com`, `firebasevertexai.googleapis.com` |
| The emulator on Android | `10.0.2.2` |

`nsh-firebase check` lists the grants missing for the products an app imports.

## Where calls go

- A call goes to the `nsh-firebase-native` module when the app calls `useNative` and the module lists the product, then to an embedding host, then to the pure client. A 0.2.0 host that does not answer `firebase.core.capabilities` still gets every call it got before.
- Firestore and Functions never go to a host. The `firebase.firestore.*` and `firebase.functions.call` handlers in `native/` remain only for 0.2.0 bundles.
- Rust's `FirebaseHost` trait has a new defaulted method, `on`, for native events. Existing implementations compile unchanged.

## Behavior that changed

- **Functions.** The emulator at `127.0.0.1:15001` is used only for `demo-` projects; 0.2.0 used it for every project. A call times out after 70 seconds with `functions/deadline-exceeded`. Rust's `with_host` and `NATIVE_CALL` are gone.
- **Firestore.** A `demo-` project goes to the emulator at `127.0.0.1:18080`; any other goes to `firestore.googleapis.com`. Reads are cached and written to NSH Storage, so they survive a restart. Call `clearPersistence` after a sign-out if the next user must not read the last one's documents offline.
- **Realtime Database.** A signed-in client uses the database's socket protocol instead of REST. A transaction that keeps conflicting fails with `database/max-retries` after 25 runs; 0.2.0 answered `committed: false`. A limit without an order is valid and orders by priority. `child` of a query is a plain reference and drops the filters.
- **Auth.** The `Auth` methods return the user as before; the new modular functions and Rust methods return a `UserCredential`.
- **Messaging.** `onNotificationOpenedApp` needs the message in the press event. A 0.2.0 host sends only the id, which `on("press")` still reports.
- **Installations.** Deleting the installation through a 0.2.0 native host fails with `core/unavailable`, because that host has no delete handler.
- **App Check.** `initializeAppCheck` makes every pure product send `X-Firebase-AppCheck`. A client made with `new AppCheck` and never activated behaves as in 0.2.0 and adds no header.
- **Core.** Options accept `databaseURL` and `authURL`; the old `databaseUrl` and `authUrl` still load. On Android, `connectEmulator` turns a loopback host into `10.0.2.2` unless `emulator.keepLoopback` is set.

## New packages

`nsh-firebase-ai`, `nsh-firebase-data-connect`, `nsh-firebase-in-app-messaging`, `nsh-firebase-app-distribution`, `nsh-firebase-phone-number-verification`, `nsh-firebase-native` and `nsh-firebase-cli` are new and not on crates.io. Until they are, depend on them, and on the updated 0.2.0 crates, by `path` from a clone ([setup.md](setup.md)).
