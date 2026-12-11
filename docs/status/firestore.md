# Firestore status

Cloud Firestore is `tsx/firestore` and `crates/nsh-firebase-firestore`. Both hold the same names (snake case in Rust), codes and behavior. Both run on every target over the v1 REST API and the Listen WebChannel. Nothing calls the host. The `firebase.firestore.*` host handlers stay for bundles built with 0.2.0.

Reads go to the server. Listeners keep an in-memory view of what they watch, and writes pass through an in-memory queue that the view applies at once. There is no disk cache yet: `W4-firestore-advanced` in the plan adds it, and `contract/pending/firestore` stays until it lands.

## What works

| Area | TSX | Rust |
|---|---|---|
| Instances and named databases | `getFirestore(app?, databaseId?)`, `initializeFirestore`, `terminate` | `get_firestore`, `initialize_firestore`, `terminate` |
| Emulator, with a mock user | `connectFirestoreEmulator(fs, host, port, { mockUserToken })` | `use_emulator(host, port, mock_user_token)` |
| Settings | `host`, `ssl`, `ignoreUndefinedProperties` | `host`, `ssl` |
| Reading | `getDoc`, `getDocFromServer`, `getDocs`, `getDocsFromServer` | `reference.get()`, `query.get()` |
| Writing | `setDoc` with `merge` and `mergeFields`, `updateDoc`, `addDoc`, `deleteDoc`, `writeBatch` | `set`, `set_with`, `update`, `update_fields`, `add`, `delete`, `batch` |
| Field values | `serverTimestamp`, `increment`, `arrayUnion`, `arrayRemove`, `deleteField`, `FieldValue.minimum`, `FieldValue.maximum` | `FieldValue` |
| Types | `Timestamp`, `GeoPoint`, `Bytes`, `VectorValue`, `DocumentReference`, `Date` | `Value`, which keeps `i64` and `f64` apart |
| Queries | `where` with the ten operators, `and`, `or`, `orderBy`, `limit`, `limitToLast`, the four cursors, `collectionGroup` | the same, and `*_document` for a cursor at a document |
| Aggregates | `getCountFromServer`, `getAggregateFromServer` | `query.count()`, `query.aggregate(...)` |
| Transactions | `runTransaction(fs, update, { maxAttempts, timeout })` | `fs.run_transaction(options, update)` |
| Converters | `withConverter` | `with_converter`, and `SerdeConverter` for a serde type |
| Listeners | `onSnapshot` on a document or a query, with `includeMetadataChanges`; `onSnapshotsInSync` | `on_snapshot` on a `DocumentReference` or a `Query`, with `SnapshotListenOptions`; `on_snapshots_in_sync` |
| Changes and metadata | `docChanges()` with `oldIndex` and `newIndex`, `metadata.hasPendingWrites`, `metadata.fromCache` | `doc_changes()` with `old_index` and `new_index`, `metadata()` |
| Network | `enableNetwork`, `disableNetwork`, `waitForPendingWrites`, `getListenStats` | `enable_network`, `disable_network`, `wait_for_pending_writes`, `listen_stats` |

The calls of 0.2.0 that take paths (`fs.getDoc(path)`, `fs.runQuery(query)` and the rest) still work.

A request carries the app's ID token and App Check token. A 401 renews the token once. `setAuthToken` and a mock user replace the app's token.

A project whose id starts with `demo-` goes to `127.0.0.1:18080` unless the app names an emulator. Every other project goes to `https://firestore.googleapis.com`, and its nsh.json must grant that host in `capabilities.network`.

## Listeners

A listener opens the Listen WebChannel at `{host}/google.firestore.v1.Firestore/Listen/channel` and adds one target per listener. TSX reads the back channel as a stream (`CI=0`). Rust long-polls it (`CI=1`) through the stream module of `nsh-firebase-core`, because its plain fetch returns only whole bodies. A broken channel comes back after 1 s, doubling to 60 s, and asks the server to resume from each target's resume token. A 401 renews the token once before the wait starts.

The engine is the same in both languages: `LiveEngine` in `engine.ts` and `engine.rs`. It follows the server's target changes (`ADD`, `CURRENT`, `RESET`, `REMOVE` and the snapshot at a read time), keeps the documents of each target, and listens again with no resume token when an existence filter disagrees. A view raises a snapshot at each consistent read time. It matches and orders its documents with the Firestore value order, so a local write shows in the right place before the server answers. A target the server removes with a cause ends its listener with that code, such as `firestore/permission-denied`.

Every write enters the queue. While the network is on it is sent at once, as before. While it is off it waits, the view shows it with `hasPendingWrites`, and `enableNetwork` sends the waiting writes. A write the server refuses leaves the view and rejects with the server's code. `waitForPendingWrites` resolves when every write queued before it has an answer. `terminate` stops the listeners and rejects the waiting writes with `firestore/cancelled`.

A transaction takes no lock. It commits with the version of each document it read, and runs again after a conflict, up to five times with a growing delay. A document that was read and not written is verified too.

## Limits

- Integers past 2^53 lose digits in TSX, where a number is a double. Rust keeps them.
- `Timestamp` keeps microseconds on the wire, as the server does.
- The whole answer to a query is read before its first document is given.
- A failed query or write is not repeated. Only a transaction is.
- `cacheSizeBytes` is checked and otherwise ignored; `persistence`, `localCache` and the long polling settings are ignored until there is a disk cache.
- The view and the queue live in memory. Waiting writes are lost when the app stops.
- While the network is off, reads, queries, aggregates and transactions fail with `firestore/unavailable`. Only writes wait.
- A `serverTimestamp` reads as null in the view until the server's document arrives.
- A query listener's first snapshot waits for the server unless the network is off; it never comes from another listener's documents.
- The listen handshake sends the request headers twice: as HTTP headers and in the `headers` form field that the JS SDK uses. It does not use the `gsessionid` routing parameter. CI covers the emulator only; production is unverified.
- A Rust listener needs a running NSH app, since its channel runs as an engine task. Outside one, `on_snapshot` fails with `firestore/unavailable`.
- A Rust `Firestore` belongs to the thread that asked for it, so references of two threads are not equal.
- CI runs against the Firestore emulator. Production is unverified.

## Tests

- `contract/engine-vectors/firestore` holds values, field paths, queries, writes, transactions and errors. `engine_vectors.rs` and `firestore-vectors.test.tsx` both run it.
- The same folder holds the live vectors: the value order (`order.json`), local query matching (`matching.json`), writes applied to the view (`mutations.json`), target scenarios with doc changes, metadata, acknowledgements, rejections, existence filters and leaks (`watch.json`), and WebChannel framing (`channel.json`). `engine_vectors.rs` and `firestore-live-vectors.test.tsx` both run them.
- `tests/firestore_ui.rs` and `examples/tsx-app/tests/firestore.test.tsx` run the client against a scripted network.
- `tests/emulator_firestore.rs` and `examples/tsx-app/tests/emulator/firestore.sandbox.test.tsx` run against the emulator: a document of every value type, composite, cursor and collection group queries, aggregates, batches, contended transactions and security rules.
- `tests/emulator_firestore_live.rs` and `examples/tsx-app/tests/emulator/firestore-live.sandbox.test.tsx` run listeners against the emulator: two clients see each other's writes, a write made with the network off shows at once and reaches the server after `enableNetwork`, and an unsubscribed listener hears nothing more and leaves no target, document, write or channel behind.

CI: @@RUNS@@

## Parity with React Native Firebase

| Name | State | Note |
|---|---|---|
| `getFirestore`, `initializeFirestore`, `connectFirestoreEmulator`, `terminate`, `setLogLevel`, `SDK_VERSION` | done | |
| `CACHE_SIZE_UNLIMITED` | done | Accepted; there is no cache yet. |
| `doc`, `collection`, `collectionGroup`, `refEqual` | done | |
| `getDoc`, `getDocFromServer`, `getDocs`, `getDocsFromServer`, `snapshotEqual` | done | |
| `DocumentSnapshot`, `QuerySnapshot`, `SnapshotMetadata`, `DocumentChange` | done | A one-time read is always from the server, so its `fromCache` and `hasPendingWrites` are false. |
| `addDoc`, `setDoc`, `updateDoc`, `deleteDoc`, `writeBatch`, `WriteBatch` | done | |
| `runTransaction`, `Transaction` | done | |
| `FieldValue`, `serverTimestamp`, `increment`, `arrayUnion`, `arrayRemove`, `deleteField` | done | |
| `FieldPath`, `documentId` | done | |
| `Timestamp`, `GeoPoint`, `Bytes`, `VectorValue`, `vector` | done | |
| `query`, `where`, `and`, `or`, `orderBy`, `limit`, `limitToLast`, `startAt`, `startAfter`, `endAt`, `endBefore`, `queryEqual` | done | |
| `Filter`, `QueryConstraint`, `QueryFieldFilterConstraint`, `QueryCompositeFilterConstraint`, `QueryOrderByConstraint`, `QueryLimitConstraint`, `QueryStartAtConstraint`, `QueryEndAtConstraint` | done | |
| `getCountFromServer`, `getAggregateFromServer`, `count`, `sum`, `average`, `AggregateField`, `AggregateQuerySnapshot`, `aggregateFieldEqual`, `aggregateQuerySnapshotEqual` | done | |
| `onSnapshot`, `onSnapshotsInSync`, `waitForPendingWrites`, `enableNetwork`, `disableNetwork` | done | The view and the write queue are in memory. |
| `getDocFromCache`, `getDocsFromCache` | missing | Need the disk cache: `W4-firestore-advanced`. |
| `clearPersistence`, `clearIndexedDbPersistence`, `loadBundle`, `LoadBundleTask`, `namedQuery`, `getPersistentCacheIndexManager`, `enablePersistentCacheIndexAutoCreation`, `disablePersistentCacheIndexAutoCreation`, `deleteAllPersistentCacheIndexes` | missing | Need the disk cache: `W4-firestore-advanced`. |

## Parity with FlutterFire

Everything in the table above has the same state for FlutterFire's names. It also has `Timestamp.fromMicros`, `FieldValue.minimum` and `FieldValue.maximum`, which are here. `setIndexConfigurationFromJSON` and the pipelines are missing and belong to `W4-firestore-advanced`.
