# Firestore status

Cloud Firestore is `tsx/firestore` and `crates/nsh-firebase-firestore`. Both hold the same names (snake case in Rust), codes and behavior, and both run on every target over the v1 REST API. Nothing calls the host. The `firebase.firestore.*` host handlers stay for bundles built with 0.2.0.

Reads and writes go to the server. There are no listeners, no cache and no offline queue yet: `W3-firestore-live` and `W4-firestore-advanced` in the plan add them, and `contract/pending/firestore` stays until they land.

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

The calls of 0.2.0 that take paths (`fs.getDoc(path)`, `fs.runQuery(query)` and the rest) still work.

A request carries the app's ID token and App Check token. A 401 renews the token once. `setAuthToken` and a mock user replace the app's token.

A project whose id starts with `demo-` goes to `127.0.0.1:18080` unless the app names an emulator. Every other project goes to `https://firestore.googleapis.com`, and its nsh.json must grant that host in `capabilities.network`.

A transaction takes no lock. It commits with the version of each document it read, and runs again after a conflict, up to five times with a growing delay. A document that was read and not written is verified too.

## Limits

- Integers past 2^53 lose digits in TSX, where a number is a double. Rust keeps them.
- `Timestamp` keeps microseconds on the wire, as the server does.
- The whole answer to a query is read before its first document is given.
- A failed query or write is not repeated. Only a transaction is.
- `cacheSizeBytes` is checked and otherwise ignored; `persistence`, `localCache` and the long polling settings are ignored until there is a cache and a listener.
- A Rust `Firestore` belongs to the thread that asked for it, so references of two threads are not equal.
- CI runs against the Firestore emulator. Production is unverified.

## Tests

- `contract/engine-vectors/firestore` holds values, field paths, queries, writes, transactions and errors. `engine_vectors.rs` and `firestore-vectors.test.tsx` both run it.
- `tests/firestore_ui.rs` and `examples/tsx-app/tests/firestore.test.tsx` run the client against a scripted network.
- `tests/emulator_firestore.rs` and `examples/tsx-app/tests/emulator/firestore.sandbox.test.tsx` run against the emulator: a document of every value type, composite, cursor and collection group queries, aggregates, batches, contended transactions and security rules.

CI: @@RUNS@@

## Parity with React Native Firebase

| Name | State | Note |
|---|---|---|
| `getFirestore`, `initializeFirestore`, `connectFirestoreEmulator`, `terminate`, `setLogLevel`, `SDK_VERSION` | done | |
| `CACHE_SIZE_UNLIMITED` | done | Accepted; there is no cache yet. |
| `doc`, `collection`, `collectionGroup`, `refEqual` | done | |
| `getDoc`, `getDocFromServer`, `getDocs`, `getDocsFromServer`, `snapshotEqual` | done | |
| `DocumentSnapshot`, `QuerySnapshot`, `SnapshotMetadata` | done | Always from the server, so `fromCache` and `hasPendingWrites` are false. |
| `addDoc`, `setDoc`, `updateDoc`, `deleteDoc`, `writeBatch`, `WriteBatch` | done | |
| `runTransaction`, `Transaction` | done | |
| `FieldValue`, `serverTimestamp`, `increment`, `arrayUnion`, `arrayRemove`, `deleteField` | done | |
| `FieldPath`, `documentId` | done | |
| `Timestamp`, `GeoPoint`, `Bytes`, `VectorValue`, `vector` | done | |
| `query`, `where`, `and`, `or`, `orderBy`, `limit`, `limitToLast`, `startAt`, `startAfter`, `endAt`, `endBefore`, `queryEqual` | done | |
| `Filter`, `QueryConstraint`, `QueryFieldFilterConstraint`, `QueryCompositeFilterConstraint`, `QueryOrderByConstraint`, `QueryLimitConstraint`, `QueryStartAtConstraint`, `QueryEndAtConstraint` | done | |
| `getCountFromServer`, `getAggregateFromServer`, `count`, `sum`, `average`, `AggregateField`, `AggregateQuerySnapshot`, `aggregateFieldEqual`, `aggregateQuerySnapshotEqual` | done | |
| `onSnapshot`, `onSnapshotsInSync`, `waitForPendingWrites`, `enableNetwork`, `disableNetwork`, `getDocFromCache`, `getDocsFromCache` | missing | Need the listener and the local view: `W3-firestore-live`. |
| `clearPersistence`, `clearIndexedDbPersistence`, `loadBundle`, `LoadBundleTask`, `namedQuery`, `getPersistentCacheIndexManager`, `enablePersistentCacheIndexAutoCreation`, `disablePersistentCacheIndexAutoCreation`, `deleteAllPersistentCacheIndexes` | missing | Need the disk cache: `W4-firestore-advanced`. |

## Parity with FlutterFire

Everything in the table above has the same state for FlutterFire's names. It also has `Timestamp.fromMicros`, `FieldValue.minimum` and `FieldValue.maximum`, which are here. `setIndexConfigurationFromJSON` and the pipelines are missing and belong to `W4-firestore-advanced`.
