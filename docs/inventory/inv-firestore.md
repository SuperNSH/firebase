# Parity inventory: Cloud Firestore and Data Connect

Read from source on 2026-12-11. Nothing was built or run. Line numbers for "ours" are in this repository; RNFB lines are in refs/react-native-firebase/packages/firestore/lib; FlutterFire lines are in refs/flutterfire/packages/cloud_firestore/cloud_firestore/lib/src (and firebase_data_connect/firebase_data_connect/lib/src). Claims marked "from knowledge" or "unverified" were not checked against source.

NSH v0.9.0 is tag 24aaed6ca in the nsh checkout (read with `git show v0.9.0:...`). nsh-upstream is 0.8.0 and has no v0.9.0 tag; do not use it.

## A. Summary

- We have five document calls (get, set, add, delete, run one-filter query). Everything else is missing: listeners, transactions, batches, updateDoc, field values, typed values, cursors, composite filters, aggregates, collection groups, cache, bundles, pipelines. Data Connect is absent.
- What exists is not production ready: the default URL is the emulator, a document with a timestamp cannot be read, and the native handlers drop orderBy, lose error codes, can crash iOS, and send no signed-in user.
- The native Firestore handlers cannot run in a packaged app. They exist only in the example hosts.
- Nothing in either product needs a platform SDK. Everything can work over HTTP and WebSocket on all targets.

## B. Recommended path: one pure implementation, delete the native Firestore handlers

1. Auth is pure, so a native Firestore SDK would have no user. The SDK reads its token from the native Auth SDK, which is not linked.
2. `nsh package` builds no Swift and no Gradle (v0.9.0 docs/dev/embedding.md: "NSH builds no Swift", "an APK assembled without Gradle"). Shipping the SDK would need nsh-native-deps, an Objective-C exception shim and JNI glue, and would cover iOS, Android and possibly macOS. Linux, Windows and web would still need the pure code.
3. The pure code is the only option that gives Linux, Windows and web the product, with one set of codes.

AGENTS.md asks that tiers stay separate and that products only existing natively fail with core/unavailable. Firestore does not only exist natively, so a pure-only Firestore fits the rule. For reference, RNFB itself offers no listeners on its non-mobile platforms (lib/web/RNFBFirestoreModule.ts:229-354 rejects them, "Not supported in the lite SDK").

Order of work: (1) production URL, emulator option, token and App Check wiring, per-app cache; (2) typed values and field paths; (3) documents:commit with updateDoc, field values, batches, transactions; (4) full query model, aggregates, collection groups; (5) references, converters, snapshots; (6) Listen stream; (7) cache and write queue; (8) Data Connect; (9) bundles; (10) pipelines.

REST endpoints (all `POST {base}/v1/projects/{p}/databases/{d}/documents:{verb}`; from knowledge of the v1 API): commit (writes with update, updateMask, updateTransforms, delete, currentDocument), batchGet, runQuery, runAggregationQuery, executePipeline.

Transactions: do what the web SDK does. batchGet without a server transaction, remember updateTime per document, commit with currentDocument {updateTime} or {exists:false}, retry with backoff on aborted or failed-precondition, five attempts, reads before writes. No lock is held, so a dead app cannot strand one.

## C. Realtime transport

Firestore has no public plain WebSocket or SSE listen endpoint. There are two wire forms of google.firestore.v1.Firestore/Listen (from knowledge):

| Transport | Targets | Notes |
|---|---|---|
| WebChannel over HTTP, `/google.firestore.v1.Firestore/Listen/channel` | all, web included | What the JS SDK uses. JSON body, so it reuses our value codec. Forward channel is a POST, back channel a GET that streams or long polls (`CI=1` asks for buffered long polls). The emulator serves it. |
| gRPC over HTTP/2 | native targets | tonic + rustls in `background(...)`. Needs protobuf and cannot run in wasm. |

Use WebChannel for both languages. NSH constraints found in source: TSX fetch streams response bodies (website/docs/networking.md:195) but Rust fetch returns the whole body, so Rust must long poll with CI=1. The engine's native HTTP stack has a 60 s response timeout (crates/nsh-engine/src/net.rs:80), so a poll must treat that as "poll again". Whether that timeout applies to every platform's fetch is unverified. FlutterFire and RNFB do not implement this; firebase-js-sdk is the reference.

The listener state machine: addTarget / removeTarget, targetChange (ADD, REMOVE, CURRENT, RESET, NO_CHANGE with resumeToken), documentChange, documentDelete, documentRemove, filter (existence filter: on a count mismatch drop the resume token and re-listen). A snapshot is emitted at a CURRENT + NO_CHANGE read time. Backoff 1 s to 60 s; on unauthenticated refresh the token once; permission-denied ends the listener with a code. Client side ordering of results needs the Firestore value comparator in both languages.

Cache: keep documents plus a mutation queue. On native, files in data_dir(); on web, NSH Storage. In-memory first is a complete, honest step: it gives metadata, latency compensation and offline writes within a run. Persist the queue second.

Interim alternative considered: polling getDoc/runQuery. Rejected, it costs reads and would fake realtime.

## D. Data Connect wire format (from FlutterFire source)

- REST: POST `https://firebasedataconnect.googleapis.com:443/v1/projects/{p}/locations/{l}/services/{s}/connectors/{c}:executeQuery` or `:executeMutation`; body `{name, operationName, variables?}`; headers x-goog-api-client, x-firebase-client, x-client-version, X-Firebase-Auth-Token, X-Firebase-AppCheck, x-firebase-gmpid. Reply `{data, errors?, extensions?{ttl}}`. Status 401 is unauthorized, others "other" (rest_transport.dart).
- Stream: `wss://{host}:{port}/ws/google.firebase.dataconnect.v1.ConnectorStreamService.Connect/{project}/locations/{l}/services/{s}` (websocket_transport.dart:69-76; note that the path has no "projects/" before the id). First frame `{name, headers}`, so tokens go in-band and the web works. Then `{requestId, subscribe|execute|resume|cancel, dataEtag?}`; replies `{requestId, data, dataEtag, errors, cancelled, extensions}`, possibly inside `result` or `error` (stream_protocol.dart).
- Reconnect 1 s doubling to 30 s, ten attempts; in-flight mutations fail, subscriptions resend; a uid change reconnects, a token refresh sends a headers-only frame; the socket closes when idle.
- Emulator: the Data Connect emulator needs the firebase suite plus PostgreSQL (PGlite), so CI needs a `dataconnect` entry in emulator/firebase.json (unverified).

## E. Host call trace

| Handler | TSX / Rust args | iOS reads | Android reads | Reply | Mismatch |
|---|---|---|---|---|---|
| firestore.getDoc | {path} | path (swift:399) | path (java:350) | {exists, data} | typed values fail (iOS) or become null (Android) |
| firestore.setDoc | {path, data, merge?} | path, data, merge (swift:413) | same (java:367) | iOS {}, Android true | path not validated by the client; special values impossible |
| firestore.addDoc | {collectionPath, data} | same (swift:430) | same (java:383) | {id} | 30 s timeout offline, duplicate on retry |
| firestore.deleteDoc | {path} | path | path | iOS {}, Android true | none that matters |
| firestore.runQuery | {collectionPath, where?, orderBy?: array, limit?} | where object, orderBy object (swift:487), limit | same (java:437) | {docs:[{id,data}]} | orderBy array vs object: dropped |
| errors | | reply.reject(prose) | reply.reject(prose) | ERR_NSH_HOST_ERROR | no firestore/* code survives |
| events | none registered | none | none | | no listener support |

Known bugs listed in the task are in other products and were not rechecked, except one: "no real HostChannel for Rust". Confirmed: nsh-firebase-core host.rs:17 declares the trait, and no non-test type implements it. NSH 0.9 has what is needed: nsh_core::element::host_call_with, host_post and on_host_event (crates/nsh-core/src/element/ambient.rs:1345-1415).

## F. Bugs

| # | Where | What | Platforms |
|---|---|---|---|
| 1 | tsx/core/tier.ts:60; tsx/firestore/firestore.ts:141 | The tier is native whenever `host.available()` is true, whoever the host is. Any embedding app that registers one unrelated handler or sends one event, and any web page with a host, routes every Firestore call to handlers that do not exist. The result is core/host-error while plain REST would have worked. | web, macOS, Linux, Windows, iOS, Android when embedded |
| 2 | native/* handlers; examples/host-ios, examples/host-android | Firestore handlers are only registered by the two example hosts. An app made by `nsh package` has no HostChannel handlers, so it runs the pure tier. There is no macOS host (Package.swift:6 lists iOS only). The native Firestore code is unreachable in a packaged app. | iOS, Android, macOS packaged |
| 3 | tsx/firestore/firestore.ts:35,171; crates/nsh-firebase-firestore/src/firestore.rs:25 | Default base URL is the emulator, http://127.0.0.1:18080. A shipped app that does not pass restBase talks to localhost. Nothing selects PRODUCTION_BASE. | all |
| 4 | native handlers + tsx/auth, crates/nsh-firebase-auth | Auth is pure only and no native Auth SDK is linked (Package.swift, build.gradle), and setAuthToken is never sent to the host. Native Firestore requests carry no user, so rules see request.auth == null. | iOS, Android hosts |
| 5 | tsx/firestore/firestore.ts:63-71; crates/nsh-firebase-firestore/src/firestore.rs:91-107 | setDoc/set_doc does not validate the path in the native branch (documentsUrl/document_url runs only on REST). On iOS `db.document(path)` with an odd segment count raises an NSException that Swift cannot catch, so the app dies. Android catches it. | iOS crash |
| 6 | NshFirebase.swift:412-441,458-479 | Other Objective-C exceptions reach the SDK unchecked and abort the app: nested arrays or reserved `__x__`/empty keys in setData, empty or oversized arrays for in/not-in/array-contains-any, field paths such as `a..b` or with `~*/[]`. SDK behaviour from knowledge, not run. | iOS crash |
| 7 | NshFirebase.swift:487; NshFirebase.java:437; wire.ts:257; wire.rs:354 | orderBy mismatch: both clients send an array [{field,direction}], both hosts read one object. The sort is silently dropped, and with limit the wrong documents come back. | iOS, Android hosts |
| 8 | NshFirebase.swift:407; NshFirebase.java:359; Json.java stringify | Native replies pass raw SDK values. iOS: a Timestamp, GeoPoint, reference, bytes or NaN makes JSONSerialization fail and NSH rejects with "the embedding app's answer is not JSON". Android: JSONObject.wrap turns the same values into null, silent data loss (from knowledge of org.json). | iOS, Android hosts |
| 9 | wire.rs:450; wire.ts:324 | Pure tier: one timestampValue, geoPointValue, referenceValue or bytesValue field makes getDoc, or the whole runQuery, fail with firestore/invalid-data. Every document written with serverTimestamp() by another client is unreadable. | all |
| 10 | NshFirebase.swift:404 etc.; NshFirebase.java:362 etc.; error.ts:23 | Error codes are lost in the native tier: hosts reject with prose, JS sees ERR_NSH_HOST_ERROR and reports core/host-error. firestore/permission-denied and the rest never appear. Breaks the same-codes rule. | iOS, Android hosts |
| 11 | tier.ts:16 (host.call has a 30 s default timeout: nsh-core host_channel.rs DEFAULT_CALL_TIMEOUT) | Offline native writes: the SDK completes a write only when the server acks, so setDoc/addDoc reject with core/timeout after 30 s although the write is queued and lands later. An addDoc retry then duplicates the document. | iOS, Android hosts |
| 12 | NshFirebase.swift:396; NshFirebase.java:355 | Native tier ignores the FirebaseApp name, FirebaseOptions, restBase and emulator setting. It always uses the default app and production of the bundled config. | iOS, Android hosts |
| 13 | wire.ts:517; wire.rs:687 | REST errors of :runQuery come back as a JSON array `[{"error":{...}}]` (production behaviour from knowledge). Both parsers read `.error` on the array, miss it, and fall back to the HTTP status: a missing index (FAILED_PRECONDITION, HTTP 400) is reported as firestore/invalid-argument with the raw body as message. | all |
| 14 | wire.ts:463-477; wire.rs:626-638 | A 200 stream that ends in an `error` element is skipped silently, so a truncated result looks complete. | all |
| 15 | firestore.ts:59; firestore.rs:79 | Every 404 becomes exists:false, including "The database (default) does not exist". A misconfigured project looks like missing documents. | all |
| 16 | wire.ts:400-427; wire.rs:548-580 | Merge masks are not quoted. Keys such as `my-key`, `1st`, `first name` pass the check but are not valid unquoted field paths, so the server rejects them. Keys with a dot are refused instead of being backtick quoted. SDKs accept all of these. set(merge) with {} is refused as well. | all |
| 17 | crates/nsh-firebase-firestore/src/wire.rs:402-407,467-471 | Rust i64 values past 2^53 are written as doubles and read back as f64: silent corruption of 64-bit ids. Rust has no reason to follow the JS number limit. Tests pin the wrong behaviour (wire.rs:734,795). | all (Rust) |
| 18 | crates/nsh-firebase-firestore/src/wire.rs:467 | `parsed.abs()` overflows for integerValue -9223372036854775808: panic in debug builds. | all (Rust) |
| 19 | wire.rs:261; wire.ts:177 | runQuery sends `parent` in the body as well as the URL. The JS SDK strips it because the REST mapping binds it from the path. Emulator accepts it; production not verified. | all, unverified |
| 20 | firestore.ts:33,170 | setAuthToken is per object and `firestore(app)` makes a new object each call, so a token set on one is missing on the next. No refresh when the one-hour id token expires. | all (TSX) |
| 21 | examples/host-ios/Sources/HostController.swift:78; MainActivity.java:51; examples/*/nsh.json | Granted network hosts are 127.0.0.1 only. Nothing documents that a real app needs firestore.googleapis.com (and firebasedataconnect.googleapis.com) in capabilities.network, else every call is core/access-denied. | all |
| 22 | options.ts:24; options.rs emulator | 127.0.0.1 inside an Android emulator is the device itself. Neither client maps it to 10.0.2.2 as both references do (FirestoreModule.ts useEmulator; firestore.dart:143). | Android |
| 23 | wire.rs:435-446,512-518 vs wire.ts:313-320,374-375 | Rust/TSX parity drift: a non-array arrayValue.values is [] in Rust and invalid-data in TS; mapValue.fields null is invalid-response in Rust and {} in TS. | all |
| 24 | docs/parity.md (Firestore row says Native: No); Cargo.toml description and docs/status/firestore.md (native routing) | Docs contradict each other and the code about whether a native Firestore tier exists. | docs |
| 25 | NshFirebase.java:377,404 | Contract drift: setDoc/deleteDoc reply `true` on Android and {} on iOS. Clients ignore it. | Android, harmless |
| 26 | tsx/firestore/firestore.ts:130 | A docs entry without data is cast to Record although it is null. | TSX, minor |

## G. Per-API matrix

Status: missing, partial (exists with limits), broken (exists and gives wrong results). "pure" means HTTP or WebSocket on every target.

### 1. Instance, settings, network

| API | RNFB | FlutterFire | nsh-firebase today (Rust + TSX + iOS + Android) | Status | How to build it | Priority |
|---|---|---|---|---|---|---|
| getFirestore(app?) / instance | modular.ts:84 | firestore.dart:25 | `Firestore::new(&app)` firestore.rs:22; `firestore(app)` firestore.ts:170, a new uncached object per call, always on the emulator URL unless restBase is passed | broken | Cache per (app, databaseId); default to PRODUCTION_BASE, emulator only when configured | core |
| named database: getFirestore(app, databaseId) | modular.ts:86-87 | instanceFor(databaseId) firestore.dart:30 | `DEFAULT_DATABASE` hard coded: wire.rs:9,79; wire.ts:7,115; native handlers use the default instance (NshFirebase.swift:396, NshFirebase.java:355) | missing | pure | secondary |
| connectFirestoreEmulator(host, port, {mockUserToken}) | modular.ts:385 | useFirestoreEmulator firestore.dart:116 (maps localhost to 10.0.2.2 on Android) | restBase / with_rest_base only, pure tier only. `EmulatorOptions` has no firestore key (options.ts:8, options.rs:25) | partial | pure | core |
| initializeFirestore / settings(host, ssl, persistence, cacheSizeBytes, ignoreUndefinedProperties, serverTimestampBehavior) | modular.ts:370, types/firestore.ts:70 | settings firestore.dart:272; Settings settings.dart | only FirestoreSettings{restBase} firestore.ts:166 | missing | pure | secondary |
| CACHE_SIZE_UNLIMITED | modular.ts:83 | Settings.CACHE_SIZE_UNLIMITED | none | missing | pure | niche |
| experimental long polling, localCache, web tab managers | types (web only) | web only | none | missing | web-only tuning; accept and ignore | niche |
| enableNetwork / disableNetwork | modular.ts:331,335 | firestore.dart:218,199 | none | missing | pure (engine flag) | secondary |
| terminate | modular.ts:354 | firestore.dart:307 | none | missing | pure | secondary |
| clearPersistence / clearIndexedDbPersistence | modular.ts:339,350 | firestore.dart:101 | none | missing | pure (delete the store) | secondary |
| waitForPendingWrites | modular.ts:358 | firestore.dart:321 | none | missing | pure (write queue) | secondary |
| onSnapshotsInSync | modular.ts:230 | snapshotsInSync firestore.dart:224 | none | missing | pure (engine event) | secondary |
| setLogLevel / setLoggingEnabled | modular.ts:395 | firestore.dart:379 | none | missing | pure | niche |
| persistentCacheIndexManager: enable/disable auto creation, deleteAllIndexes | modular.ts:529-547 | firestore.dart:325; persistent_cache_index_manager.dart | none | missing | pure: no-op or local index table | niche |
| setIndexConfigurationFromJSON / Index classes | not in RNFB | firestore.dart:374 | none | missing | pure: accept, record | niche |
| auth token attached automatically, refreshed | native SDK | native SDK | manual setAuthToken (firestore.ts:39, firestore.rs:41), ignored in the native tier; no refresh, no 401 retry | broken | pure: subscribe to our Auth | core |
| App Check header | native SDK | native SDK | none | missing | pure: X-Firebase-AppCheck | core |

### 2. References and paths

| API | RNFB | FlutterFire | nsh-firebase today (Rust + TSX + iOS + Android) | Status | How to build it | Priority |
|---|---|---|---|---|---|---|
| collection(path), doc(path), auto id doc() | modular.ts:134,171 | firestore.dart:68,204; collection_reference.dart:33 | paths are strings; no reference objects | missing | pure | core |
| CollectionReference: id, path, parent, doc, add | FirestoreCollectionReference.ts:46-71 | collection_reference.dart:11-33 | addDoc only | partial | pure | core |
| DocumentReference: id, path, parent, collection, get/set/update/delete/onSnapshot | FirestoreDocumentReference.ts:98-311 | document_reference.dart:15-92 | getDoc/setDoc/deleteDoc by path | partial | pure | core |
| refEqual / queryEqual / snapshotEqual | modular.ts:207; query.ts:404; snapshot.ts:130 | == operators | none | missing | pure | secondary |
| collectionGroup(id) | modular.ts:218 | firestore.dart:182 | none; `from` never sets allDescendants (wire.rs:266, wire.ts:181) | missing | pure | core |
| FieldPath, documentId() | FieldPath.ts; modular/FieldPath.ts:20 | FieldPath, FieldPath.documentId | dotted strings only; no quoting | missing | pure | core |
| withConverter (doc, collection, query) / FirestoreDataConverter | types/firestore.ts:351 | document_reference.dart:92; query.dart:188 | none | missing | pure: closure pair in TS, serde in Rust | core |

### 3. Reads

| API | RNFB | FlutterFire | nsh-firebase today (Rust + TSX + iOS + Android) | Status | How to build it | Priority |
|---|---|---|---|---|---|---|
| getDoc | modular/query.ts:342 | document_reference.dart:51 | Rust firestore.rs:49, TS firestore.ts:43, iOS swift:398, Android java:349. Returns {exists,data} only | broken | pure; fix type decoding | core |
| getDocFromCache / getDocFromServer / GetOptions.source | query.ts:352,362 | get_options.dart | none | missing | pure, needs cache | secondary |
| getDocs(query) | query.ts:372 | query.dart:74 | runQuery | partial | pure | core |
| getDocsFromCache / FromServer | query.ts:380,388 | GetOptions | none | missing | pure, needs cache | secondary |
| DocumentSnapshot: id, ref, metadata, exists(), data(options), get(fieldPath), isEqual | FirestoreDocumentSnapshot.ts:111-174 | document_snapshot.dart:29-53 | {exists,data}; createTime/updateTime/ref dropped | partial | pure | core |
| QuerySnapshot: docs, size, empty, metadata, query, forEach, docChanges | FirestoreQuerySnapshot.ts:97-171 | query_snapshot.dart | array of {id,data}; no ref, so a subcollection result cannot be addressed | partial | pure | core |
| SnapshotMetadata fromCache / hasPendingWrites | FirestoreSnapshotMetadata.ts | snapshot_metadata.dart | none | missing | pure | core |
| SnapshotOptions.serverTimestamps / serverTimestampBehavior | types/firestore.ts:223 | GetOptions | none | missing | pure, needs the write queue | secondary |

### 4. Realtime listeners

| API | RNFB | FlutterFire | nsh-firebase today (Rust + TSX + iOS + Android) | Status | How to build it | Priority |
|---|---|---|---|---|---|---|
| onSnapshot(doc) | modular/snapshot.ts:34 | document_reference.dart:57 | none on any tier; no host handler, no event | missing | pure Listen stream (section C) | core |
| onSnapshot(query) | modular/snapshot.ts:87 | query.dart:87 | none | missing | pure Listen stream | core |
| includeMetadataChanges, source: default or cache | types/firestore.ts:213 | snapshots(source) query.dart:87 | none | missing | pure, needs cache | secondary |
| docChanges / DocumentChange type, oldIndex, newIndex | FirestoreDocumentChange.ts | document_change.dart | none | missing | pure: diff of ordered sets | core |
| unsubscribe; observer form (next, error, complete) | snapshot.ts:34-118 | StreamSubscription.cancel | none | missing | pure | core |

### 5. Writes

| API | RNFB | FlutterFire | nsh-firebase today (Rust + TSX + iOS + Android) | Status | How to build it | Priority |
|---|---|---|---|---|---|---|
| setDoc | modular.ts:269 | document_reference.dart:67 | Rust firestore.rs:91; TS firestore.ts:63; iOS swift:412; Android java:366 | partial | fix validation and codes | core |
| setDoc merge: true | SetOptions | SetOptions.merge | present; mask keys unquoted, empty map refused | broken | pure: backtick-quote mask segments | core |
| setDoc mergeFields | types/firestore.ts:178 | set_options.dart | none | missing | pure: updateMask | core |
| updateDoc(map) / updateDoc(field, value, ...), dotted paths, must exist | modular.ts:289-299 | document_reference.dart:44 | none | missing | pure: commit with updateMask and currentDocument.exists | core |
| addDoc | modular.ts:322 | collection_reference.dart:26 | present; id from the server so a retry duplicates | partial | client-made id, commit | core |
| deleteDoc | query.ts:396 | document_reference.dart:36 | present | partial | ok | core |
| writeBatch: set, update, delete, commit | modular.ts:525; FirestoreWriteBatch.ts | write_batch.dart | none | missing | pure: documents:commit | core |
| runTransaction(fn, {maxAttempts, timeout}); Transaction get/set/update/delete | modular.ts:399; FirestoreTransaction.ts | firestore.dart:252; transaction.dart | none | missing | pure: batchGet, then commit with updateTime preconditions, retry on aborted/failed-precondition | core |
| offline write queue and latency compensation | native SDK | native SDK | none. Native SDK queues, but the 30 s host timeout reports failure for a write that later lands | missing | pure engine | core |

### 6. Field values and types

| API | RNFB | FlutterFire | nsh-firebase today (Rust + TSX + iOS + Android) | Status | How to build it | Priority |
|---|---|---|---|---|---|---|
| serverTimestamp | modular/FieldValue.ts:24 | field_value.dart:45 | none | missing | pure: setToServerValue transform | core |
| increment | FieldValue.ts:36 | field_value.dart:50 | none | missing | pure: increment transform | core |
| arrayUnion / arrayRemove | FieldValue.ts:28,32 | field_value.dart:28,37 | none | missing | pure: appendMissingElements / removeAllFromArray | core |
| deleteField | FieldValue.ts:20 | field_value.dart:41 | none | missing | pure: mask without value | core |
| FieldValue.minimum / maximum | not in RNFB | field_value.dart:58,65 | none | missing | pure: minimum / maximum transforms | niche |
| FieldValue.isEqual | FieldValue.ts:96 | == | none | missing | pure | niche |
| Timestamp: now, fromDate, fromMillis, fromMicros, toDate, toMillis, seconds, nanoseconds, isEqual, toJSON, fromJSON, compare | FirestoreTimestamp.ts | timestamp.dart | reading one fails the whole document (wire.rs:450, wire.ts:324); iOS rejects the reply; Android reads null | broken | pure: timestampValue | core |
| GeoPoint: latitude, longitude, isEqual, toJSON, fromJSON | FirestoreGeoPoint.ts | geo_point.dart | as Timestamp | broken | pure: geoPointValue | core |
| DocumentReference as a value | typemap.ts (reference) | message codec | as Timestamp | broken | pure: referenceValue | core |
| Bytes / Blob: fromBase64String, fromUint8Array, toBase64, toUint8Array | modular/Bytes.ts; FirestoreBlob.ts | blob.dart | as Timestamp | broken | pure: bytesValue | core |
| VectorValue / vector(): toArray, isEqual, toJSON | FirestoreVectorValue.ts; modular/VectorValue.ts:20 | vector_value.dart | a vector arrives as the map {__type__: "__vector__", value: [...]} in the pure tier | partial | pure: that map form | secondary |
| NaN, Infinity, -Infinity, -0 | typemap.ts | native codec | NaN and infinities are invalid-data; -0 is written as a string double | partial | pure: proto3 JSON strings | secondary |
| 64-bit integers | JS number | int | Rust writes i64 past 2^53 as a double and reads it as one (wire.rs:402,467) | broken | pure: keep i64 in Rust; number in TS | core |
| double and integer kept apart | double/integer typemap | int/double | Rust `1.0` becomes integerValue (wire.rs:402) | partial | typed Value enum in Rust | secondary |
| undefined handling / ignoreUndefinedProperties | FirestoreModule.ts:settings | settings.dart | undefined throws invalid-data (wire.ts:290) | partial | pure | secondary |

### 7. Queries

| API | RNFB | FlutterFire | nsh-firebase today (Rust + TSX + iOS + Android) | Status | How to build it | Priority |
|---|---|---|---|---|---|---|
| where, ten operators | query.ts:269 | query.dart:154 | one filter per query: wire.rs:248, wire.ts:92 | partial | pure: compositeFilter | core |
| several where (implicit and) | query() | chained where | none | missing | pure | core |
| and() / or() / Filter.and / Filter.or | query.ts:282,286; FirestoreFilter.ts | filters.dart:222,293 | none | missing | pure: compositeFilter AND/OR | core |
| equality with null, isNaN | where | isNull query.dart:672 | null is sent as fieldFilter EQUAL NULL_VALUE; the official JS SDK sends unaryFilter IS_NULL (not verified whether the server takes both); NaN impossible | partial | pure: unaryFilter | secondary |
| orderBy, several | query.ts:290 | query.dart:103 | pure ok; both native handlers drop it (client sends an array, they read an object) | broken | fix or delete the handlers | core |
| limit | query.ts:334 | query.dart:78 | ok on all | partial | ok | core |
| limitToLast | query.ts:338 | query.dart:84 | none | missing | pure: reverse order, reverse result | core |
| startAt / startAfter / endAt / endBefore by values | query.ts:297-330 | query.dart:49-141 | none | missing | pure: startAt/endAt cursors with `before` | core |
| the same by DocumentSnapshot | query.ts | startAtDocument etc. query.dart:38-130 | none | missing | pure: implicit order by plus __name__ | core |
| query(), QueryConstraint classes | query.ts:70-246 | n/a | plain object | missing | pure | core |
| QueryPlan / explain | not in either reference | not in either reference | n/a | n/a | n/a | niche |

### 8. Aggregates, bundles

| API | RNFB | FlutterFire | nsh-firebase today (Rust + TSX + iOS + Android) | Status | How to build it | Priority |
|---|---|---|---|---|---|---|
| getCountFromServer / count() | modular.ts:409 | query.dart:193; aggregate_query.dart | none | missing | pure: runAggregationQuery | core |
| getAggregateFromServer: sum, average, count | modular.ts:417,495-503 | query.dart:197 (up to 30 fields) | none | missing | pure: runAggregationQuery | core |
| aggregateFieldEqual / aggregateQuerySnapshotEqual | modular.ts:507 | n/a | none | missing | pure | niche |
| loadBundle + LoadBundleTask progress | modular.ts:509; LoadBundleTask.ts | firestore.dart:105; load_bundle_task*.dart | none | missing | pure: length-prefixed JSON parser, needs cache | niche |
| namedQuery / namedQueryGet | modular.ts:521 | firestore.dart:157,170 | none | missing | pure, needs bundles | niche |

### 9. Pipelines (beta; the database must be Enterprise edition)

| API | RNFB | FlutterFire | nsh-firebase today (Rust + TSX + iOS + Android) | Status | How to build it | Priority |
|---|---|---|---|---|---|---|
| Firestore.pipeline(): PipelineSource collection, collectionGroup, database, documents, createFrom(query); subcollection() | pipeline-source.ts:69; subcollection.ts | pipeline_source.dart | none | missing | pure: documents:executePipeline | secondary |
| stages where, select, addFields, removeFields, sort, limit, offset, aggregate, distinct, findNearest, search, define, replaceWith, sample, union, unnest, rawStage | pipeline.ts:51 | pipeline.dart:37-807 (no define/rawStage) | none | missing | pure | secondary |
| toArrayExpression / toScalarExpression subqueries | pipeline.ts | not in FlutterFire | none | missing | pure | niche |
| execute(pipeline, options); PipelineSnapshot.results, executionTime; PipelineResult data/get/ref/id/createTime/updateTime; pipelineResultEqual | pipeline_impl.ts; pipeline-result.ts | pipeline.dart:66; pipeline_snapshot.dart; ExecuteOptions.indexMode | none | missing | pure | secondary |
| expression functions (names in appendix A) | expressions.ts | pipeline_expression.dart | none | missing | pure: each one is {functionValue:{name,args}}; a table, not code | secondary |
| vector search findNearest | stage_options.ts:81 | pipeline.dart:411 | none | missing | pure | secondary |

### 10. Data Connect (FlutterFire only; RNFB has no package)

| API | RNFB | FlutterFire | nsh-firebase today (Rust + TSX + iOS + Android) | Status | How to build it | Priority |
|---|---|---|---|---|---|---|
| FirebaseDataConnect.instanceFor(connectorConfig, cacheSettings) | none | firebase_data_connect.dart | no crate, no module, no handler (rg for data connect finds nothing in crates, tsx or native) | missing | pure | core |
| ConnectorConfig(location, connector, serviceId) | none | dataconnect_options.dart | none | missing | pure | core |
| useDataConnectEmulator(host, port, isSecure, automaticHostMapping) | none | firebase_data_connect.dart | none | missing | pure | core |
| query(name, deser, ser, vars) -> QueryRef.execute(fetchPolicy) | none | core/ref.dart:257-290 | none | missing | pure: POST :executeQuery | core |
| mutation(...) -> MutationRef.execute | none | core/ref.dart:579 | none | missing | pure: POST :executeMutation | core |
| QueryRef.subscribe() stream | none | core/ref.dart:422; websocket_transport.dart | none | missing | pure: JSON over WebSocket, section D | core |
| cache: CacheSettings{storage, maxAge}, QueryFetchPolicy preferCache/cacheOnly/serverOnly, DataSource | none | cache_data_types.dart:141-165; cache/*.dart | none | missing | pure: memory first, then Storage | secondary |
| errors: DataConnectError(unavailable, unauthorized, cacheMiss, codecFailed, other), DataConnectOperationError with path segments | none | dataconnect_error.dart | none | missing | pure | core |
| Optional, AnyValue, Timestamp, (de)serializers | none | optional.dart, any_value.dart, timestamp.dart | none | missing | pure | secondary |
| generated SDK support (CallerSDKType) | none | common_library.dart | none | missing | header only; codegen is out of scope of the client | niche |

## H. Crash risk on Linux, Windows and web

Nothing in the Firestore code can crash these targets today. host.available() is false there, so calls go over fetch and fail with a code. Exceptions: the debug-only overflow (bug 18), and misrouting when the app is embedded by a host (bug 1). Rules for the new code: no gRPC or rusqlite dependency in the wasm build, no std::thread or tokio on wasm, no unwrap on server data, and every listener must end with a code or an unsubscribe.

## Appendix A. Pipeline expression functions

RNFB: abs, add, and, array, arrayAgg, arrayAggDistinct, arrayConcat, arrayContains, arrayContainsAll, arrayContainsAny, arrayFilter, arrayFirst, arrayFirstN, arrayGet, arrayIndexOf, arrayIndexOfAll, arrayLast, arrayLastIndexOf, arrayLastN, arrayLength, arrayMaximum, arrayMaximumN, arrayMinimum, arrayMinimumN, arraySlice, arraySum, arrayTransform, arrayTransformWithIndex, ascending, average, avg, byteLength, ceil, charLength, coalesce, collectionId, concat, conditional, constant, cosineDistance, count, countAll, countDistinct, countIf, currentDocument, currentTimestamp, descending, divide, documentId, documentMatches, dotProduct, endsWith, eq, equal, equalAny, euclideanDistance, exists, exp, field, first, floor, geoDistance, greaterThan, greaterThanOrEqual, gt, gte, ifAbsent, ifError, ifNull, isAbsent, isError, isType, join, last, length, lessThan, lessThanOrEqual, like, ln, log, log10, logicalMaximum, logicalMinimum, lt, lte, ltrim, map, mapEntries, mapGet, mapKeys, mapMerge, mapRemove, mapSet, mapValues, maximum, minimum, mod, multiply, nor, not, notEqual, notEqualAny, or, parent, pow, rand, regexContains, regexFind, regexFindAll, regexMatch, reverse, round, rtrim, score, split, sqrt, startsWith, stringConcat, stringContains, stringIndexOf, stringRepeat, stringReplaceAll, stringReplaceOne, stringReverse, substring, subtract, sum, switchOn, timestampAdd, timestampDiff, timestampExtract, timestampSubtract, timestampToUnixMicros, timestampToUnixMillis, timestampToUnixSeconds, timestampTruncate, toLower, toUpper, trim, trunc, type, unixMicrosToTimestamp, unixMillisToTimestamp, unixSecondsToTimestamp, variable, vectorLength, xor

FlutterFire (method names, includes typed variants): abs, absField, absStatic, add, addField, addFieldNumber, addNumber, addStatic, addStaticNumber, alias, and, array, arrayAgg, arrayAggDistinct, arrayConcat, arrayConcatMultiple, arrayConcatStatic, arrayContainsAll, arrayContainsAllField, arrayContainsAllFrom, arrayContainsAllValues, arrayContainsAllWithExpression, arrayContainsAny, arrayContainsElement, arrayContainsElementStatic, arrayContainsField, arrayContainsValue, arrayFilter, arrayFilterStatic, arrayFirst, arrayFirstN, arrayIndexOf, arrayIndexOfAll, arrayLast, arrayLastIndexOf, arrayLastN, arrayLength, arrayLengthField, arrayLengthStatic, arrayMaximum, arrayMaximumN, arrayMinimum, arrayMinimumN, arrayReverse, arrayReverseField, arrayReverseStatic, arraySlice, arraySliceStatic, arraySum, arraySumField, arraySumStatic, arrayTransform, arrayTransformStatic, arrayTransformWithIndex, arrayTransformWithIndexStatic, as, asBoolean, ascending, average, bitAnd, bitAndBytes, bitLeftShift, bitLeftShiftLiteral, bitNot, bitOr, bitOrBytes, bitRightShift, bitRightShiftLiteral, bitXor, bitXorBytes, coalesce, collectionId, concat, concatStatic, conditional, conditionalValues, constant, Constant, constantBlob, constantBoolean, constantBytes, constantDateTime, constantDocumentReference, constantGeoPoint, constantNumber, constantString, constantTimestamp, constantVector, count, countDistinct, currentTimestamp, descending, divide, divideNumber, divideStatic, documentId, documentIdFromRef, documentMatches, equal, equalAny, equalField, equalStatic, equalStaticValue, equalValue, exists, existsField, field, fieldPath, first, greaterThan, greaterThanField, greaterThanOrEqual, greaterThanOrEqualStatic, greaterThanOrEqualValue, greaterThanStatic, greaterThanStaticValue, greaterThanValue, ifAbsent, ifAbsentStatic, ifAbsentValue, ifAbsentValueStatic, ifError, ifErrorStatic, ifErrorValue, ifNull, ifNullValue, isAbsent, isAbsentField, isAbsentStatic, isError, isErrorStatic, isType, isTypeStatic, join, joinField, joinLiteral, joinStatic, joinStaticLiteral, last, length, lengthField, lengthStatic, lessThan, lessThanField, lessThanOrEqual, lessThanOrEqualStatic, lessThanOrEqualValue, lessThanStatic, lessThanStaticValue, lessThanValue, ltrim, map, mapEntries, mapGet, mapGetLiteral, mapKeys, mapSet, mapValues, maximum, minimum, modulo, moduloNumber, moduloStatic, multiply, multiplyNumber, multiplyStatic, nor, not, notEqual, notEqualAny, notEqualStatic, notEqualStaticValue, notEqualValue, nullValue, or, parent, parentFromRef, rand, rawFunction, regexFind, regexFindAll, rtrim, split, splitLiteral, splitStatic, stringIndexOf, stringRepeat, stringReplaceAll, stringReplaceAllLiteral, stringReplaceAllStatic, stringReplaceOne, stringReplaceOneLiteral, substring, substringLiteral, substringStatic, subtract, subtractNumber, subtractStatic, sum, switchOn, timestampAdd, timestampAddLiteral, timestampDiff, timestampDiffStatic, timestampExtract, timestampSubtract, timestampSubtractLiteral, timestampTruncate, toLowerCase, toLowerCaseField, toLowerCaseStatic, toUpperCase, toUpperCaseField, toUpperCaseStatic, trim, trimField, trimStatic, trunc, type, Type, xor
