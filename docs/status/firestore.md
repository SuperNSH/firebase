# Firestore status

Cloud Firestore is `tsx/firestore` and `crates/nsh-firebase-firestore`. Both hold the same names (snake case in Rust), codes and behavior. Both run on every target over the v1 REST API and the Listen WebChannel. Nothing calls the host. The `firebase.firestore.*` host handlers stay for bundles built with 0.2.0.

Reads go to the server, and what they return is also kept in a local cache. Listeners keep a view of what they watch, and writes pass through a queue that the view applies at once. The cache and the waiting writes are saved to NSH Storage, so they survive a restart.

## What works

| Area | TSX | Rust |
|---|---|---|
| Instances and named databases | `getFirestore(app?, databaseId?)`, `initializeFirestore`, `terminate` | `get_firestore`, `initialize_firestore`, `terminate` |
| Emulator, with a mock user | `connectFirestoreEmulator(fs, host, port, { mockUserToken })` | `use_emulator(host, port, mock_user_token)` |
| Settings | `host`, `ssl`, `ignoreUndefinedProperties` | `host`, `ssl` |
| Reading | `getDoc`, `getDocFromServer`, `getDocFromCache`, `getDocs`, `getDocsFromServer`, `getDocsFromCache` | `get`, `get_from_server`, `get_from_cache` on a reference or a query |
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
| Cache | `persistence` and `localCache: { kind }` settings, `clearPersistence`, `clearIndexedDbPersistence` | `FirestoreSettings::persistence`, `clear_persistence` |
| Bundles | `loadBundle` with `LoadBundleTask` (`onProgress`, `then`, `catch`), `namedQuery` | `load_bundle` with `LoadBundleTask` (`on_progress`, `wait`), `named_query` |
| Indexes | `setIndexConfiguration`, `getPersistentCacheIndexManager`, `enablePersistentCacheIndexAutoCreation`, `disablePersistentCacheIndexAutoCreation`, `deleteAllPersistentCacheIndexes` | `set_index_configuration`, `persistent_cache_index_manager`, `enable_index_auto_creation`, `disable_index_auto_creation`, `delete_all_indexes` |
| Pipelines | `fs.pipeline()`, `execute`, `Pipeline`, `PipelineSnapshot`, `PipelineResult`, `pipelineResultEqual`, and the expression functions in `pipelines` | `fs.pipeline()`, `execute`, `execute_with`, the same types, and the `pipelines` module |

The calls of 0.2.0 that take paths (`fs.getDoc(path)`, `fs.runQuery(query)` and the rest) still work.

A request carries the app's ID token and App Check token. A 401 renews the token once. `setAuthToken` and a mock user replace the app's token.

A project whose id starts with `demo-` goes to `127.0.0.1:18080` unless the app names an emulator. Every other project goes to `https://firestore.googleapis.com`, and its nsh.json must grant that host in `capabilities.network`.

## Listeners

A listener opens the Listen WebChannel at `{host}/google.firestore.v1.Firestore/Listen/channel` and adds one target per listener. TSX reads the back channel as a stream (`CI=0`). Rust long-polls it (`CI=1`) through the stream module of `nsh-firebase-core`, because its plain fetch returns only whole bodies. A broken channel comes back after 1 s, doubling to 60 s, and asks the server to resume from each target's resume token. A 401 renews the token once before the wait starts.

The engine is the same in both languages: `LiveEngine` in `engine.ts` and `engine.rs`. It follows the server's target changes (`ADD`, `CURRENT`, `RESET`, `REMOVE` and the snapshot at a read time), keeps the documents of each target, and listens again with no resume token when an existence filter disagrees. A view raises a snapshot at each consistent read time. It matches and orders its documents with the Firestore value order, so a local write shows in the right place before the server answers. A target the server removes with a cause ends its listener with that code, such as `firestore/permission-denied`.

Every write enters the queue. While the network is on it is sent at once, as before. While it is off it waits, the view shows it with `hasPendingWrites`, and `enableNetwork` sends the waiting writes. A write the server refuses leaves the view and rejects with the server's code. `waitForPendingWrites` resolves when every write queued before it has an answer. `terminate` stops the listeners and rejects the waiting writes with `firestore/cancelled`.

## Cache and persistence

Every document a read, a query, a listener or an acknowledged write returns goes into the cache; an older version never replaces a newer one. A document the server reports missing is kept as missing. The cache holds at most 10,000 documents and drops the oldest past that. `getDocFromCache` and `getDocsFromCache` answer from the cache with the waiting writes applied, and their metadata says `fromCache`. A document the cache has never seen fails with `firestore/unavailable`. While the network is off, `getDoc` and `getDocs` answer the same way instead of failing.

With persistence on, which is the default as in React Native Firebase, the cache, the named queries, the loaded bundles and the waiting writes are saved to NSH Storage half a second after a change, and at `terminate`. NSH keeps Storage in a file in the app's data directory on native targets and in `localStorage` on the web. The saved text is capped at 2 MiB, oldest documents first, because NSH Storage holds 5 MiB for the whole app. At the next start the waiting writes are sent again. `persistence: false` or `localCache: { kind: "memory" }` keeps everything in memory. `clearPersistence` needs a terminated instance or one that has not read or written yet, and fails with `firestore/failed-precondition` otherwise.

## Bundles

`loadBundle` reads the length-prefixed JSON of a bundle, checks it, and adds its documents and named queries to the cache in one step, so a broken bundle leaves nothing behind. Progress counts documents (a missing one counts too) and bytes after the metadata. A bundle whose id was loaded with the same or a later create time reports success at once and changes nothing. Times given as `{ seconds, nanos }` are read as well as RFC 3339 text. `namedQuery` rebuilds the query, keeping `limitToLast`.

## Indexes

`setIndexConfiguration` checks the configuration and keeps nothing: queries run on the server and the local cache needs no index. A bad configuration fails with `core/invalid-argument`. The index manager exists while persistence is on and records the auto-creation flag.

## Pipelines

`fs.pipeline()` starts from `collection`, `collectionGroup`, `database`, `documents` or `createFrom(query)`. All 17 stages are there: `where`, `select`, `addFields`, `removeFields`, `sort`, `limit`, `offset`, `aggregate`, `distinct`, `findNearest`, `search`, `define`, `replaceWith`, `sample`, `union`, `unnest` and `rawStage`. `execute` posts `{ structuredPipeline: { pipeline: { stages } } }` to `documents:executePipeline` and reads the streamed `results` and `executionTime`.

The expression functions are the React Native Firebase set: 139 functions plus `field`, `constant`, `variable`, `array`, `map`, `documentMatches`, `ascending` and `descending`. Each becomes `{ functionValue: { name, args } }` with the snake case name the JS SDK sends, so `eq` is `equal`, `avg` is `average` and `countAll` is `count` with no argument. In TSX they are in the `pipelines` namespace, because `and`, `or`, `count`, `sum` and `average` already name query helpers. Rust has them in `nsh_firebase_firestore::pipelines`. A first argument given as text is a field; later ones are constants. Rust takes the arguments after the first as one value or a tuple, and a list for `and`, `or` and the other variadic functions. Rust's one-argument functions such as `round` and `trim` take no optional second argument; `Expression::function(name, args)` builds any call. Expressions also have `as` (`r#as` in Rust), `ascending`, `descending`, the comparisons, `subtract`, `multiply`, `divide`, `exists`, `isAbsent`, `and`, `or` and the aggregates.

A transaction takes no lock. It commits with the version of each document it read, and runs again after a conflict, up to five times with a growing delay. A document that was read and not written is verified too.

## Limits

- Integers past 2^53 lose digits in TSX, where a number is a double. Rust keeps them.
- `Timestamp` keeps microseconds on the wire, as the server does.
- The whole answer to a query is read before its first document is given.
- A failed query or write is not repeated. Only a transaction is.
- `cacheSizeBytes` is checked and otherwise ignored; the cache is bounded by document count and the saved text by size. The long polling settings are ignored.
- The cache is per app, endpoint and database, not per user. Call `clearPersistence` after a sign-out if the next user must not read the last one's documents offline.
- Documents written with a server transform leave the cache until the server sends them back.
- While the network is off, aggregates and transactions fail with `firestore/unavailable`. Reads answer from the cache and writes wait.
- A listener does not see documents that only a bundle brought; they show once the server sends them.
- Pipelines need an Enterprise edition database. The emulator does not serve `executePipeline`, so only the request and response shapes are tested; production is unverified. The wire shapes of `define`, `search`, `variable` and the execute options follow the JS SDK from knowledge and are the least certain.
- `createFrom` refuses a query with cursors (`core/invalid-argument`). Subqueries (`toArrayExpression`, `toScalarExpression`, `subcollection`) are not built.
- A `serverTimestamp` reads as null in the view until the server's document arrives.
- A query listener's first snapshot waits for the server unless the network is off; it never comes from another listener's documents.
- The listen handshake sends the request headers twice: as HTTP headers and in the `headers` form field that the JS SDK uses. It does not use the `gsessionid` routing parameter. CI covers the emulator only; production is unverified.
- A Rust listener needs a running NSH app, since its channel runs as an engine task. Outside one, `on_snapshot` fails with `firestore/unavailable`.
- A Rust `Firestore` belongs to the thread that asked for it, so references of two threads are not equal.
- CI runs against the Firestore emulator. Production is unverified.

## Tests

- `contract/engine-vectors/firestore` holds values, field paths, queries, writes, transactions and errors. `engine_vectors.rs` and `firestore-vectors.test.tsx` both run it.
- The same folder holds the live vectors: the value order (`order.json`), local query matching (`matching.json`), writes applied to the view (`mutations.json`), target scenarios with doc changes, metadata, acknowledgements, rejections, existence filters and leaks (`watch.json`), and WebChannel framing (`channel.json`). `engine_vectors.rs` and `firestore-live-vectors.test.tsx` both run them.
- The same folder holds the cache steps (`cache.json`), bundles with their exact progress (`bundles.json`), the pipeline function names, `executePipeline` requests and responses (`pipelines.json`), and index configurations (`indexes.json`). `pipeline_vectors.rs`, `tests/wire.rs` and `firestore-advanced.test.tsx` run them; the last two also load bundles, read from the cache offline with a waiting write, and check `clearPersistence` through the public API.
- `tests/firestore_ui.rs` and `examples/tsx-app/tests/firestore.test.tsx` run the client against a scripted network.
- `tests/emulator_firestore.rs` and `examples/tsx-app/tests/emulator/firestore.sandbox.test.tsx` run against the emulator: a document of every value type, composite, cursor and collection group queries, aggregates, batches, contended transactions and security rules.
- `tests/emulator_firestore_live.rs` and `examples/tsx-app/tests/emulator/firestore-live.sandbox.test.tsx` run listeners against the emulator: two clients see each other's writes, a write made with the network off shows at once and reaches the server after `enableNetwork`, and an unsubscribed listener hears nothing more and leaves no target, document, write or channel behind.

CI: Fast run [48864590510](https://github.com/SuperNSH/firebase/actions/runs/48864590510) passed the vectors, the scripted client tests and both emulator suites, listeners included, at `04999db`. The cache, bundle, index and pipeline tests landed after it and have no passing run yet.

## Parity with React Native Firebase

| Name | State | Note |
|---|---|---|
| `getFirestore`, `initializeFirestore`, `connectFirestoreEmulator`, `terminate`, `setLogLevel`, `SDK_VERSION` | done | |
| `CACHE_SIZE_UNLIMITED` | done | Accepted; the cache is bounded by document count instead. |
| `doc`, `collection`, `collectionGroup`, `refEqual` | done | |
| `getDoc`, `getDocFromServer`, `getDocs`, `getDocsFromServer`, `snapshotEqual` | done | |
| `DocumentSnapshot`, `QuerySnapshot`, `SnapshotMetadata`, `DocumentChange` | done | A read from the server has `fromCache` and `hasPendingWrites` false; a read from the cache says so. |
| `addDoc`, `setDoc`, `updateDoc`, `deleteDoc`, `writeBatch`, `WriteBatch` | done | |
| `runTransaction`, `Transaction` | done | |
| `FieldValue`, `serverTimestamp`, `increment`, `arrayUnion`, `arrayRemove`, `deleteField` | done | |
| `FieldPath`, `documentId` | done | |
| `Timestamp`, `GeoPoint`, `Bytes`, `VectorValue`, `vector` | done | |
| `query`, `where`, `and`, `or`, `orderBy`, `limit`, `limitToLast`, `startAt`, `startAfter`, `endAt`, `endBefore`, `queryEqual` | done | |
| `Filter`, `QueryConstraint`, `QueryFieldFilterConstraint`, `QueryCompositeFilterConstraint`, `QueryOrderByConstraint`, `QueryLimitConstraint`, `QueryStartAtConstraint`, `QueryEndAtConstraint` | done | |
| `getCountFromServer`, `getAggregateFromServer`, `count`, `sum`, `average`, `AggregateField`, `AggregateQuerySnapshot`, `aggregateFieldEqual`, `aggregateQuerySnapshotEqual` | done | |
| `onSnapshot`, `onSnapshotsInSync`, `waitForPendingWrites`, `enableNetwork`, `disableNetwork` | done | Waiting writes are saved with the cache and sent again after a restart. |
| `getDocFromCache`, `getDocsFromCache` | done | Waiting writes are applied; an unknown document fails with `firestore/unavailable`. |
| `clearPersistence`, `clearIndexedDbPersistence` | done | Both clear the saved cache in NSH Storage. |
| `loadBundle`, `LoadBundleTask`, `namedQuery` | done | Listeners do not see bundled documents until the server sends them. |
| `getPersistentCacheIndexManager`, `enablePersistentCacheIndexAutoCreation`, `disablePersistentCacheIndexAutoCreation`, `deleteAllPersistentCacheIndexes` | done | No-ops that record the flag; queries run on the server. |

## Parity with FlutterFire

Everything in the table above has the same state for FlutterFire's names. It also has `Timestamp.fromMicros`, `FieldValue.minimum` and `FieldValue.maximum`, which are here. `setIndexConfigurationFromJSON` is `setIndexConfiguration` with JSON text. The pipelines are here with the React Native Firebase names; FlutterFire's typed variants (`addNumber`, `equalStatic` and the like) are the same functions with a constant argument.
