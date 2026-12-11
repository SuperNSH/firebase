# Realtime Database status

Realtime Database is `tsx/database` and `crates/nsh-firebase-database`. Both speak the database's socket protocol, version 5, and hold the same names, codes and behavior. The engine is tested in both languages with the same cases, in `contract/engine-vectors/database`.

## What works

| Area | TSX | Rust |
|---|---|---|
| Database | `getDatabase(app, url?)` | `get_database(&app, url)` |
| Another socket, for tests | `new Database(app, { url, openSocket })` | `Database::with_sockets(&app, url, transport)` |
| Read | `get(query)`, `onValue`, `onChildAdded`, `onChildChanged`, `onChildMoved`, `onChildRemoved`, `off` | the same in snake case; a listener is a `Subscription` and ends when it is dropped |
| Write | `set`, `update`, `remove`, `push`, `setPriority`, `setWithPriority`, `runTransaction`, `purgeOutstandingWrites` | the same in snake case |
| Presence | `onDisconnect(ref)`, `ref(db, ".info/connected")`, `goOffline`, `goOnline` | the same in snake case |
| Queries | `query(ref, orderByChild("n"), startAt(1, "key"), limitToLast(5))` | `query(&r, [order_by_child("n"), start_at(1, Some("key")), limit_to_last(5)])` |
| Disk | `setPersistenceEnabled`, `setPersistenceCacheSizeBytes`, `keepSynced` | the same in snake case |
| Lists | `FirebaseList`, `FirebaseSortedList` | the same |
| Emulator | `connectDatabaseEmulator(db, host, port, { mockUserToken })` | `connect_database_emulator(&db, host, port, token)` |

The 0.2.0 classes still work: `db.ref("a").get()`, `set`, `listen`, `onValue()` and the rest. Signed out they use REST and Server-Sent Events, as before. Signed in they use the socket, because REST takes the token in the URL.

## Behavior to know

- A write shows at once in the app's own listeners. If the server refuses it, the old value comes back and the call fails with `database/permission-denied`.
- A write made without a connection waits for one, so its promise or future waits too. `purgeOutstandingWrites` ends the waiting ones with `database/write-cancelled`.
- `get` fails with `database/unavailable` after three seconds without a connection, or thirty seconds after one.
- A dropped connection is opened again after a random wait that grows to five minutes. Listeners, writes and gets go on; a transaction that was sent fails with `database/disconnected`.
- A new auth token is sent over the open connection. Signing out keeps the connection and ends the listeners the rules no longer allow.
- A transaction runs its function at most 25 times, then fails with `database/max-retries`. In 0.2.0 it answered `committed: false`.
- A limit without an order is valid and orders by priority. In 0.2.0 it was an error.
- `child` of a query is a plain reference. In 0.2.0 it kept the filters.
- With persistence on, listened data and waiting writes are kept in NSH's `Storage`, apart for each user. NSH holds 5 MiB for the whole app, so the database keeps at most 2 MiB whatever size is set. Saved data is dropped oldest first.
- An app needs `network` grants for its database host. A connection NSH refuses fails every waiting call with `core/access-denied`.
- On `*.firebaseio.com` and `*.firebasedatabase.app` the server may move a client to another host of the same domain, so grant the wildcard.

## Parity with React Native Firebase

| Name | State | Note |
|---|---|---|
| `SDK_VERSION`, `getDatabase`, `connectDatabaseEmulator` | done | |
| `ref`, `refFromURL`, `child` | done | |
| `get`, `onValue`, `onChildAdded`, `onChildChanged`, `onChildMoved`, `onChildRemoved`, `off` | done | In Rust `off` takes no callback; drop its subscription instead. |
| `set`, `update`, `remove`, `push`, `setPriority`, `setWithPriority` | done | |
| `runTransaction`, `onDisconnect`, `increment`, `serverTimestamp` | done | |
| `query`, `orderByChild`, `orderByKey`, `orderByPriority`, `orderByValue` | done | |
| `startAt`, `startAfter`, `endAt`, `endBefore`, `equalTo`, `limitToFirst`, `limitToLast` | done | |
| `goOffline`, `goOnline`, `keepSynced`, `getServerTime` | done | |
| `setPersistenceEnabled`, `setPersistenceCacheSizeBytes` | done | At most 2 MiB is kept. |
| `setLoggingEnabled`, `enableLogging` | done | In Rust a logger function is core's `on_log`. |
| `forceWebSockets` | done | There is no other transport. |
| `forceLongPolling` | excluded | Long polling is the web SDK's fallback for browsers without WebSockets. The call fails with `core/unavailable`. |

FlutterFire's `FirebaseList` and `FirebaseSortedList` are here; its `FirebaseAnimatedList`, `FirebaseAnimation` and `FirebaseDatabaseQueryBuilder` are Flutter widgets and are not. Its `purgeOutstandingWrites` is here under that name.

## Limits

- The tests use the emulator and fake sockets. A production database, with its host redirects, is unverified.
- The socket in a browser and on a device is unverified.
- App Check tokens are sent, but the emulator does not enforce them, so a refused token is tested only through the fake socket's protocol.
- A write waiting when the user changes is sent as the new user, as in the JavaScript SDK.
- A list helper has no rendered test; the tests read its callbacks.
