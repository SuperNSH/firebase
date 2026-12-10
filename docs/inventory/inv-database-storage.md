# Parity inventory: Realtime Database and Cloud Storage

Read-only review, branch chore/nsh-0.9. Nothing was built or run. Our paths are relative to this repository; NSH citations are at tag v0.9.0 (24aaed6ca) of the nsh checkout. nsh-upstream is 0.8 and must not be used. RNFB/FF are the two reference checkouts. JS SDK lines come from a local copy of @firebase/database 1.1.5 and @firebase/storage 0.14.6 under ps/nutter-tools/node_modules/.bun.

## Verdict

1. Neither product has any native code. No `firebase.database.*` or `firebase.storage.*` handler exists in NshFirebase.swift or NshFirebase.java, and neither FirebaseDatabase nor FirebaseStorage is linked (native/ios/NshFirebase/Package.swift, native/android/build.gradle). So there are no host calls to mismatch in this area.
2. Keep it that way. Every core API works over WebSocket or REST on all targets; the platform SDKs would cover only iOS, Android and (through custom hosts) macOS, and Linux, Windows and web would still need the pure path. The only native-only item is uploading from content:// and ph:// URIs.
3. 34 database gaps, 27 storage gaps, 32 bugs (24 in or around this area, 8 pre-known ones confirmed).
4. The largest item is replacing SSE with the Realtime Database socket protocol. It unlocks onDisconnect, presence, .info, child events, offline queue, working Rust listeners, and takes the token out of URLs.

## Recommended implementation

### Realtime Database: one sync engine, two ports

Socket protocol (verified in the JS SDK source, not against a live server):

| Item | Value | JS SDK line |
|---|---|---|
| URL | `wss://<host>/.ws?v=5&ns=<ns>`, optional `ls` (last session), `p` (app id), `ac` (App Check) | 900-910, 1839 |
| Frames | strings over 16384 chars are split; a first frame holds the count | 1791, 2039 |
| Keep-alive | send `0` every 45 s of silence | 1792, 2094 |
| Control types | `h` handshake, `s` shutdown, `r` reset to another host, `e` error, `o` pong | 2237-2510 |
| Client actions | `q` listen, `n` unlisten, `g` get, `p` put, `m` merge, `o`/`om`/`oc` onDisconnect, `auth`/`unauth`, `appcheck` | 3276-3611 |
| Server pushes | `d` data, `m` merge, `c` listen revoked, `ac` auth revoked, `apc` App Check revoked | 3641-3658 |
| Query object | `sp sn sin ep en ein l vf i` | 6710-6745 |
| Transactions | put with hash `h`; status `datastale` means retry, max 25 | 3564, 11433, 10830 |
| Reconnect | 1 s to 5 min, x1.3, reset after 30 s connected; re-send listens, queued puts and onDisconnects | 3209-3213 |

- TSX transport: `connect` from `websocket` or the global WebSocket. Present on every target including web. NSH caps a message at 8 MiB and 32 sockets per app, both fine. The database host and its `*.firebaseio.com` / `*.firebasedatabase.app` siblings must be in capabilities.network, because the server can reset the client to another host.
- Rust transport: NSH 0.9 has no public Rust socket (`runtime/websocket.rs` is pub(crate), System.websocket is None on every native platform). Use tokio-tungstenite 0.28 with rustls-platform-verifier 0.7 inside the crate on native; both are in Cargo.lock through nsh-core. NSH initialises that verifier on Android (nsh-platform-android/src/host.rs:613), so the major version must match. On wasm32 use web-sys::WebSocket, which website/docs/web.md documents. Deliver events to the engine thread through a channel read by a spawned task, which also removes the EngineReconnect panic.
- Rust sockets skip NSH capability checks; say so in the docs.
- Inject the transport as a trait so headless tests script it; prove it against the emulator in CI on Linux.
- Keep REST for one-shot get/shallow and as the fallback when the socket cannot open.
- Disk persistence: serialise the sync tree per app+user through NSH Storage/fs. Second phase.

### Storage

- Fix the task state machine first (session loss, pause race, cancel), then add retry with backoff, adaptive chunks, canceled/success states.
- Rust files: `std::fs` in `blocking()`, read by slice. Web: reject with core/unavailable.
- TSX files: `fs/promises` up to 64 MiB read and 8 MiB write. Anything larger needs a small Rust `#[native_module]` inside the nshm, which means tsx/ stops being TSX-only (docs/decisions.md says it currently is). That module should take `sys: System` and use `System::readable_file` so capability checks still hold. On web throw core/unavailable for paths and accept Blob/File.
- Downloads with progress: stream response.body in TSX; HTTP Range requests in Rust. Range support on `alt=media` is assumed, not verified.
- On web, object downloads need a CORS rule on the bucket; document it.

### Both

Add a token hook on FirebaseApp in core (ID token and App Check token providers) that auth and app-check register with, so database, storage, firestore and functions pick them up without setAuthToken/withAuth.

### Linux, Windows, web safety

Nothing here loads a platform SDK, so there is no missing-symbol risk. Remaining panics to remove in Rust: EngineReconnect off-thread (bug list), mutex `.expect` poisoning in listener.rs when a listener callback panics while report() holds the cache lock (listener.rs:139-143), and push_id indexing with a negative clock (push.rs:25).

## Implemented today

### Realtime Database

| API | Where | Note |
|---|---|---|
| ref(path), child(path) | tsx/database/database.ts:53,122; database.rs:61,79 | see child() bug |
| set, remove | database.ts:138,148; database.rs:148,168 | REST PUT / DELETE |
| update (multi-path) | database.ts:144; database.rs:155 | REST PATCH; Android HttpURLConnection accepts PATCH (unverified here, believed true from AOSP) |
| orderByChild, orderByKey, orderByValue | database.ts:189-199; database.rs:228-240 | ordering bug in TS |
| startAt, endAt, equalTo (value) | database.ts:201-211; database.rs:243-255 | key argument missing |
| limitToFirst, limitToLast | database.ts:213-219; database.rs:258-265 | requires orderBy, see gap |
| push id generation | push.ts; push.rs | matches nextPushId |
| onValue as signals | database.ts:229; database.rs:299 | TSX works, Rust has no transport |

### Cloud Storage

| API | Where | Note |
|---|---|---|
| upload bytes, resumable with progress | storage.ts:68; storage.rs:68 | 256 KiB slices |
| resume across launches (sessionUrl) | storage.ts:72; storage.rs:72 | Rust bug, see above |
| download to memory | storage.ts:99; storage.rs:119 | no size cap |
| getMetadata, updateMetadata | storage.ts:117,125; storage.rs:140,153 |  |
| delete | storage.ts:149; storage.rs:202 |  |
| list one page | storage.ts:135; storage.rs:173 | strings, not refs |
| download URL | storage.ts:108; storage.rs:130 |  |

## Gap matrix

"SDK" = needs a platform SDK or platform API. "Pure" = can work on iOS, Android, macOS, Linux, Windows and web. Exceptions: file paths do not exist on web.

### Realtime Database

| API | Status | SDK | Pure | Priority | Evidence |
|---|---|---|---|---|---|
| Live listeners in Rust (onValue / on / listen) | broken | no | yes | core | No StreamTransport ships: crates/nsh-firebase-database/src/listener.rs:25 is a trait, implemented only in tests and by examples/rust-app/src/firebase.rs:52 (WholeBodyStream awaits the full body of an endless SSE stream, so nothing arrives). NSH 0.9 Rust fetch returns whole bodies only (NSH website/docs/networking.md). Fix: WebSocket transport in the crate. |
| Persistent realtime connection (wire protocol v5 over wss://host/.ws) | missing | no | yes | core | tsx/database and crates/nsh-firebase-database are REST+SSE only. Prerequisite for onDisconnect, presence, .info, write queue, childEvents on one socket. TSX has global WebSocket / `websocket` connect (already imported at tsx/core/http.ts:1); Rust has no public NSH socket API (nsh-core runtime/websocket.rs is pub(crate)) so use tokio-tungstenite 0.28 + rustls (already in Cargo.lock) and web-sys on wasm. |
| onDisconnect(): set, setWithPriority, update, remove, cancel | missing | no | yes | core | RNFB DatabaseOnDisconnect.ts:150 lines; FF on_disconnect.dart:14-28. No match in crates/ or tsx/. Wire actions o/om/oc (firebase-js-sdk database index.esm.js:3540-3556). |
| Presence: .info/connected | missing | no | yes | core | .info is client-synthesised by SDKs; our ref(".info/connected") would issue a REST GET (tsx/database/database.ts:128). |
| .info/serverTimeOffset and getServerTime() | missing | no | yes | secondary | RNFB database/lib/index.ts:97,321. Handshake ts gives the offset. No equivalent here. |
| onChildAdded / onChildChanged / onChildMoved / onChildRemoved with previousChildKey | missing | no | yes | core | RNFB modular/query.ts:177-292, FF query.dart:57-70. Ours only reports the whole value (tsx/database/listener.ts:6, listener.rs:12). |
| on(event, cb, cancelCb) / cancel reason and error delivery to listeners | partial | no | yes | core | tsx/database/listener.ts:86 swallows every stream error; Listener type carries only value+status. listener.rs:293 drops the failure message. |
| off(eventType, cb) / Unsubscribe | partial | no | yes | secondary | ListenHandle.off() per listener only (listener.ts:99, listener.rs:104). RNFB has modular off() throwing (query.ts:329) so the per-handle form is enough for modular parity. |
| once(eventType) / { onlyOnce: true } | missing | no | yes | secondary | RNFB modular/query.ts:125, FF query.dart:31. Only get(). |
| get() returning DataSnapshot | partial | no | yes | core | Ours returns raw Json\|null (database.ts:128, database.rs:122). |
| DataSnapshot: key, ref, val, exists, child, hasChild, hasChildren, forEach, size, priority, exportVal, toJSON | missing | no | yes | core | RNFB DatabaseDataSnapshot.ts:37-201. No snapshot type in tsx/database/index.ts or crates/.../lib.rs. forEach order matters because JS objects reorder integer keys. |
| DatabaseReference: key, parent, root, toString/url, isEqual, toJSON | missing | no | yes | secondary | RNFB DatabaseReference.ts:66-78; ours exposes db, path, query in TS (database.ts:244-248) and nothing public in Rust (database.rs:71-75, fields private). |
| refFromURL(url) | missing | no | yes | secondary | RNFB index.ts:266, FF firebase_database.dart:78. |
| getDatabase(app, url) / multiple database instances | partial | no | yes | secondary | tsx/database/database.ts:60 takes app only; Rust Database::from_app (database.rs:36) is uncached and has no url argument. |
| connectDatabaseEmulator / useDatabaseEmulator (runtime call, mockUserToken, ns) | partial | no | yes | secondary | Only the options.emulator block (tsx/core/options.ts:49). No `ns` parameter is ever sent and no Android 127.0.0.1->10.0.2.2 mapping (RNFB/FF do both). |
| runTransaction(ref, fn, {applyLocally}) / abort / TransactionResult snapshot | partial | no | yes | core | database.ts:158, database.rs:180. No applyLocally, no intermediate events, no snapshot type, retries exhaust into committed:false rather than database/max-retries. |
| setWithPriority / setPriority / orderByPriority / priority reads | missing | no | yes | secondary | RNFB query.ts:88,305,312; FF query.dart:200. Feasible over REST (.priority, format=export, orderBy="$priority") and wire protocol. |
| startAfter / endBefore | missing | no | yes | core | RNFB query.ts:60,68; FF query.dart:99,123. tsx/database/query.ts:25 and query.rs:34 lack the fields. REST params exist (js-sdk index.esm.js:6683-6693). |
| startAt/endAt/equalTo(value, key) second argument | missing | no | yes | secondary | REST form is value,key (js-sdk index.esm.js:6695). Ours takes one argument (database.ts:201-211). |
| Query limits without orderBy (default ordering) | broken | no | yes | core | validateQuery rejects limitToLast(10) without orderBy (tsx/database/query.ts:52, query.rs:50); both SDKs allow it. Should default to $key on REST. |
| Query argument validation (positive integer limit, duplicate orderBy/limit) | partial | no | yes | niche | RNFB DatabaseQuery.ts:163-172 throws; ours silently overwrites via withQuery (database.ts:250). |
| query(ref, ...constraints) modular builders and free functions (set, update, push, child, remove, onValue, ...) | missing | no | yes | secondary | RNFB modular/query.ts:56-352. tsx/database/index.ts exports only ref and getDatabase. |
| push() without a value -> reference with key; ThenableReference | partial | no | yes | core | database.ts:152 and database.rs:174 require a value and return only the id string. pushId() is exported but the ref form is missing. |
| ServerValue.timestamp / serverTimestamp() / increment(delta) | missing | no | yes | core | RNFB index.ts:311,325; FF server_value.dart. {".sv":...} passes through REST unchanged (set just JSON.stringifies, database.ts:138) but there is no helper and no test. |
| goOnline() / goOffline() | missing | no | yes | secondary | RNFB index.ts:251,258; FF firebase_database.dart:113-117. Needs the shared connection. |
| Offline write queue, local echo of writes, latency compensation, purgeOutstandingWrites | missing | no | yes | core | docs/status/database.md "writes issued while offline are not queued (they reject)". In-memory queue is pure JS/Rust work once the socket exists (js-sdk outstandingPuts_). |
| setPersistenceEnabled / setPersistenceCacheSizeBytes (disk persistence) | missing | no | yes | secondary | RNFB index.ts:277,291; FF :101-105. Can be built on NSH Storage/fs on every target; the native SDK offers it on iOS/Android only and the JS SDK not at all. |
| keepSynced(bool) | missing | no | yes | niche | RNFB query.ts:340, FF query.dart:211. Trivial once there is a sync tree (hold a listener open). |
| setLoggingEnabled / enableLogging, forceWebSockets, forceLongPolling | missing | no | yes | niche | RNFB index.ts:281-331. Must redact tokens. |
| Automatic auth token wiring and refresh | missing | no | yes | core | Manual Database.setAuthToken (database.ts:45, database.rs:53); tsx/auth and crates/nsh-firebase-auth never call it. A token lives one hour, after which live listeners die (see bugs). |
| App Check token on requests | missing | no | yes | core | Nothing in tsx/database, tsx/storage or the crates reads app-check. Socket: `ac` param + appcheck action; a project that enforces App Check rejects every call today. |
| database/* error codes | partial | no | yes | secondary | Maps to core/access-denied, core/invalid-argument, core/network (database.ts:103). Both refs expose permission-denied, disconnected, expired-token, max-retries, unavailable, write-cancelled... (RNFB UniversalDatabaseException.java:36-77). core/access-denied also means an NSH capability refusal, so apps cannot tell the two apart. |
| update() / set(undefined) argument validation | partial | no | yes | niche | Rust rejects non-objects (database.rs:156); TS does not (database.ts:144) and set(undefined) sends a PUT with no body. |
| FirebaseAnimatedList / FirebaseList / FirebaseSortedList UI | missing | no | yes | niche | FF firebase_database/lib/ui only; RNFB has none. Optional; needs child events first. |

### Cloud Storage

| API | Status | SDK | Pure | Priority | Evidence |
|---|---|---|---|---|---|
| putFile(path) / upload from file | missing | no | yes | core | RNFB StorageReference.ts:279, FF reference.dart:98. Ours takes bytes only (tsx/storage/storage.ts:68, storage.rs:68). Rust: std::fs in blocking(). TSX: fs/promises.readFile (64 MiB cap, whole file); larger needs a Rust #[native_module] using System::readable_file. No platform SDK needed. |
| writeToFile(path) / DownloadTask to file | missing | no | yes | core | RNFB StorageReference.ts:264, FF reference.dart:153. TSX writeFile caps at 8 MiB with no append (nsh-core runtime/fs.rs:33), so files past that need a Rust native module doing Range GETs + std::fs. |
| DownloadTask progress, pause, resume, cancel | missing | no | yes | core | download() is one whole-body GET with no task (storage.ts:99, storage.rs:119). TSX can stream response.body; Rust fetch is whole-body so use Range requests. |
| Upload from content:// (Android) or ph:// asset (iOS) URIs | missing | yes | no | niche | RNFBStorageCommon.m:107-259 handles ph://; Android ContentResolver. Needs platform code; NSH Picker already yields bytes/File as the portable route. |
| putString / uploadString (raw, base64, base64url, data_url) | missing | no | yes | core | RNFB StorageReference.ts:226, FF reference.dart:103. |
| put(Blob \| ArrayBuffer) / putBlob | partial | no | yes | secondary | Only Uint8Array / Vec<u8>. A File from NSH Picker must be read by the caller first. |
| getData(maxSize) / getBytes / getBlob / getStream | partial | no | yes | secondary | download() has no size cap (OOM risk). RNFB throws not-implemented for getBytes/getBlob/getStream (storage/lib/index.ts:320-368); FF getData defaults to 10 MiB. |
| UploadTask.pause / resume / cancel | broken | no | yes | core | Present but racy and incomplete, see bugs. Return void; refs return bool. |
| TaskState canceled / success and task.snapshot (metadata, ref, task) | partial | no | yes | core | upload.ts:15 has paused\|running\|done\|error; cancel is reported as error. |
| task.on('state_changed', observer) / snapshotEvents / then / catch | partial | no | yes | core | progress signal + result promise only (upload.ts:38-39). Rust finished() polls every 16 ms (upload.rs:107). |
| list({maxResults,pageToken}) returning References | partial | no | yes | secondary | Returns path strings (wire.ts:144, wire.rs:188). |
| listAll() | missing | no | yes | core | RNFB index.ts:394, FF reference.dart:54. |
| Reference: child, parent, root, name, bucket, fullPath, storage, toString | missing | no | yes | core | tsx/storage/storage.ts:59-66 has only path; storage.rs:63-66 likewise. |
| refFromURL(gs:// and https://) and ref(storage, url) | missing | no | yes | core | RNFB index.ts:134, FF firebase_storage.dart:87. |
| getStorage(app, bucketUrl) / instanceFor(bucket) / multiple buckets | missing | no | yes | secondary | FirebaseStorage takes the app bucket only (storage.ts:34, storage.rs:23); no caching per app. |
| connectStorageEmulator / useStorageEmulator at runtime | partial | no | yes | secondary | Options block only (wire.ts:21). No Android 10.0.2.2 mapping. |
| maxUploadRetryTime / maxDownloadRetryTime / maxOperationRetryTime and set* | missing | no | yes | core | No retry of any kind: one failed chunk ends the upload (upload.ts:92, upload.rs:250). JS SDK defaults are 2 min / 10 min (storage index.esm.js:37-43). |
| updateMetadata clearing a field with null | partial | no | yes | secondary | Rust SettableMetadata uses Option<String> with None = skip (wire.rs:148-171); TS type forbids null. RNFB validateMetadata accepts null. |
| FullMetadata parity (timeCreated/updated as dates, ref, downloadTokens list) | partial | no | yes | niche | wire.ts:44-61 keeps raw strings; fields otherwise complete. |
| contentType inference from file extension | missing | no | yes | secondary | FF _withInferredContentType reference.dart:63. Ours always defaults to application/octet-stream (storage.ts:82, storage.rs:90). |
| getDownloadURL | partial | no | yes | core | Works from existing downloadTokens (storage.ts:108). Name differs (downloadUrl); no alias. |
| Automatic auth token wiring | missing | no | yes | core | withAuth(provider) must be called by hand (storage.ts:43, storage.rs:38). |
| App Check and SDK headers (X-Firebase-AppCheck, X-Firebase-GMPID, X-Firebase-Storage-Version) | missing | no | yes | core | JS SDK index.esm.js:820-830 sends them; ours sends only Authorization (storage.ts:48). |
| Error codes: bucket-not-found, project-not-found, unauthorized-app, invalid-checksum, file-not-found, invalid-url, invalid-argument | partial | no | yes | secondary | mapStatusError (wire.ts:163, upload.rs:420) knows five codes; RNFB ReactNativeFirebaseStorageCommon.java:248-305. |
| Modular free functions (ref, uploadBytes, uploadBytesResumable, getBytes, deleteObject, list, ...) | missing | no | yes | secondary | RNFB storage/lib/index.ts:234-517. tsx/storage/index.ts exports classes only. |
| Adaptive chunk size and single-request uploads for small files | partial | no | yes | secondary | Fixed 256 KiB slices plus an extra query request for every upload (upload.ts:133-187); JS SDK doubles the chunk (index.esm.js:2502). |
| md5 / checksum verification of transfers | missing | no | yes | niche | md5Hash is sent if the caller provides it; download never checks. |

## Wire contract, TSX vs Rust

No host calls. HTTP contract compared side by side:

| Operation | Request | TSX / Rust match |
|---|---|---|
| RTDB get | GET {base}/{path}.json?orderBy&startAt&endAt&equalTo&limitToFirst&limitToLast&auth | yes |
| RTDB set / update / remove | PUT / PATCH / DELETE | yes; Rust validates update is an object, TS does not |
| RTDB transaction | GET + X-Firebase-ETag, PUT + if-match | yes |
| RTDB listen | GET, Accept: text/event-stream | yes; Rust reconnecting status carries the attempt count, TS does not |
| RTDB errors | 401/403 core/access-denied, 400/404 core/invalid-argument, else core/network | yes |
| Storage upload | POST start, query, upload, finalize | yes; resume differs (Rust session loss) |
| Storage get/patch/list/delete | /v0/b/{bucket}/o | yes |
| Storage errors | 401, 402, 403, 404, else unknown | yes for HTTP status; non-JSON body: Rust storage/unknown, TS raw SyntaxError (ref calls) or core/network (uploads) |

## Bugs

| Where | What | Platforms |
|---|---|---|
| tsx/database/sse.ts:88-129; crates/nsh-firebase-database/src/sse.rs:104-132 | Live cache destroys arrays. RTDB returns sequential integer keys as JSON arrays; setAt/set_at replaces any array on the path with {} before applying a child put, so after value [a,b,c] an update at /1 leaves {"1":x} and the other items vanish from the listener. | all |
| tsx/database/sse.ts:103-122; sse.rs:104-125 | Deleting the last child leaves an empty object ({} or {a:{}}) in the listener value; RTDB has no empty nodes, so it must be null. A null put on an empty cache also yields {}. | all |
| tsx/database/listener.ts:60-63,77-78; listener.rs:251-256,276 | Every non-2xx (401 expired token, 429, 500, 503) and auth_revoked ends the listener for good as `revoked`. Tokens last one hour, so signed-in listeners stop permanently after about an hour with no reason given. Only cancel/permission should be terminal; 5xx must back off and auth_revoked must reconnect with a fresh token. | all |
| examples/rust-app/src/firebase.rs:52-68; crates/nsh-firebase-database/src/listener.rs:25 | Rust live listeners never deliver: the only shipped transport waits for the whole body of an endless stream, and its task cannot be cancelled (NoTask). The crate ships no transport. | all (Rust apps) |
| crates/nsh-firebase-database/src/listener.rs:54-58 with database.rs:307 | Crash risk: EngineReconnect calls nsh set_timeout, whose executor() does .expect("the core sets the executor") (NSH ambient.rs:335). on_value hardcodes it while StreamSink is Send+Sync, so a transport that reports a lost connection from its own thread panics. Must hop to the engine thread. | all (Rust apps) |
| tsx/database/database.ts:259; database.rs:104 + NSH nsh-engine/src/access.rs:39 | ID token leak: the token goes in the URL (?auth=), and NSH puts the full URL in the refusal message ("fetch GET <url> is not granted"), which becomes FirebaseError.message in both languages. Breaks the repo rule "never log tokens". Same for any unlisted redirect host. | all |
| tsx/database/listener.ts:86-88 | A capability refusal or invalid URL is treated as a lost connection: silent reconnect forever, no error reaches the app. Rust Sink::failed (listener.rs:293) drops the message the same way. | all |
| tsx/database/database.ts:256; database.rs:102 | A databaseURL with a query (the standard emulator form http://host:9000?ns=x) builds a broken URL because the path is appended after the query string. Emulator traffic never carries ns, so it cannot share data with other SDKs using <project>-default-rtdb. | all |
| tsx/core/options.ts:108; crates/nsh-firebase-core/src/options.rs:163 | optionsFromConfig reads `databaseUrl`, but the official Firebase web config key (and our own TS FirebaseOptions field) is `databaseURL`. A pasted config silently loses the database URL and getDatabase throws. | all |
| tsx/database/query.ts:81-90 | TS ordering is lost for integer-like child keys: Object.fromEntries always enumerates those ascending, so orderByChild/orderByValue results come back in the wrong order. Rust is right (preserve_order). Listeners are never sorted in either language. Ties are not broken by key. | all (TSX); listener part both |
| tsx/database/query.ts:128-130 vs query.rs:157 | asInt32 uses Number(key), so "", " 1", "1e3", "0x10", "01" count as integers in TS and not in Rust ("01" does in Rust too); key order differs from the server. | all (TSX) |
| tsx/database/database.ts:121-126; database.rs:79-92 | child() on a query keeps the query filters, so ref.orderByChild("x").child("k").get() sends the parent filter to the child. | all |
| tsx/database/database.ts:186; database.rs:220 | A transaction that loses 25 rounds returns committed:false as if the caller aborted; references fail with max-retries. | all |
| tsx/database/database.ts:87 | response.text() runs outside the try, so a body that breaks mid-read rejects with a raw TypeError and not a FirebaseError. tsx/storage/storage.ts:105,122,132,146 have the same hole with json()/arrayBuffer(); Rust maps bad JSON to storage/unknown (storage.rs:232), and TS UploadTask maps it to core/network (upload.ts:87). | all (TSX) |
| tsx/database/listener.ts:70-75; listener.rs | No keep-alive watchdog: a half-open socket after sleep or a network change stays `live` forever on stacks with no body deadline (NSH nsh-engine/src/net.rs on Linux/Windows has none; Android has a 60 s read timeout; the Apple timeout was not checked). | Linux, Windows; Apple unverified |
| tsx/database/sse.ts:28-41; sse.rs:35-51 | frame_end rescans the whole buffer from 0 on every chunk: quadratic on a large first put. | all |
| crates/nsh-firebase-storage/src/upload.rs:54-56,266 | Rust resume loses the session: take_session() empties session_url and only a fresh start stores it again. pause/resume twice restarts the upload from byte 0, and session_url() is None right after resume_upload or the first resume, so it cannot be persisted. TS keeps it (upload.ts:108-130). | all (Rust) |
| tsx/storage/upload.ts:63-73; upload.rs:112-129 | pause() then resume() before the current slice ends: resume() returns because state is still `running`, the paused flag stays set, and the task then pauses with nobody to resume it. result/finished() hangs, breaking "an operation never hangs". | all |
| tsx/storage/upload.ts:75-80; upload.rs:141-153 | cancel() only sets a flag checked between slices: the in-flight request is not aborted, no X-Goog-Upload-Command: cancel is sent, and cancelling during the last slice completes the upload and reports done. | all |
| tsx/storage/upload.ts:138-203; upload.rs:306-385 | Resuming a session the server already finalized sends another finalize, which fails; the JS SDK fetches metadata instead (storage index.esm.js:2461). An upload whose final reply was lost can never be confirmed. | all |
| crates/nsh-firebase-storage/src/storage.rs:115 | Rust uploads run in spawn(), owned by the component that called upload(): navigating away drops the upload silently (finished() then reports storage/canceled). TS uploads survive. No way to start a detached upload. | all (Rust) |
| tsx/storage/storage.ts:55; storage.rs:46 | Paths are trimmed but inner "//" is kept, unlike the SDK; a "folder//file" ref addresses a different object than RNFB/FF would. | all |
| examples/demo/src/screens/database.tsx:38,43 | void ref.push(...) / void ref.set(null) leave rejections unhandled; offline or denied writes disappear with no message. | all |
| scripts/test-emulator.sh, .github/workflows/ci.yml:48-50,339-369 | Only the Linux emulator job exercises database/storage against a server; Windows and macOS run unit tests only, and Rust listening is proven only with a test-only transport. README/parity "SSE listeners ... works on every target" overstates Rust. | all |
| native/ios/NshFirebase/Sources/NshFirebase/NshFirebase.swift:356 (known, confirmed) | setConsent casts to Bool; TSX sends "granted"/"denied" strings (tsx/analytics/client.ts:134), so nothing is set. | iOS |
| NshFirebase.swift:161-163; NshFirebase.java:220-221 vs tsx/analytics/client.ts:122 (known, confirmed) | setUserProperty sends {key,value}; both natives read name. | iOS, Android |
| NshFirebase.swift:168-171 vs tsx/analytics/client.ts:130 (known, confirmed) | logScreenView reads name/class; TSX sends screenName/screenClass. Android reads the right keys (NshFirebase.java:227-228). | iOS |
| NshFirebase.java:156,773,907 (known, confirmed) | requestPermission walks the application Context, which never wraps an Activity, so it always returns the current permission without asking. | Android |
| NshFirebase.java:337-345; NshFirebase.swift:386-387 (known, confirmed) | HTTP metric start/stop run back to back after the request, so duration is zero. | iOS, Android |
| NshFirebase.java:538-539 (known, confirmed) | App Check installs only DebugAppCheckProviderFactory; no Play Integrity dependency in native/android/build.gradle. | Android |
| tsx/analytics/client.ts:143; crates/nsh-firebase-analytics/src/client.rs:23 (known, confirmed) | setDebugViewEnabled posts to a name no native handler registers. | iOS, Android |
| crates/nsh-firebase-core/src/host.rs:17 (known, confirmed) | HostChannel has only test implementations. NSH 0.9 has nsh_core::prelude::host_call/host_post/on_host_event (ambient.rs:1345); the trait demands a Send future while host_call is an engine-thread future (Send-ness not verified). | all (Rust apps) |

## Not verified

- No test or emulator was run. Bugs come from reading code.
- Socket protocol: from JS SDK source; emulator behaviour not exercised.
- Android HttpURLConnection accepting PATCH at minSdk 28.
- Whether NSH surfaces unhandled promise rejections as a crash (demo database screen).
- Range support on firebasestorage alt=media.
- Server reply when finalize is sent to an already finalized session.
- Whether NSH's host_call future is Send.
