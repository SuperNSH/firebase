# Data Connect

Data Connect is HTTP and one WebSocket on every target, in Rust (`nsh-firebase-data-connect`) and TypeScript (`nsh-firebase/data-connect`). Both read the vectors in `contract/engine-vectors/data-connect`. React Native Firebase has no Data Connect; the reference is FlutterFire.

| Reference name | Status | Here |
|---|---|---|
| `FirebaseDataConnect` | done | from `getDataConnect(config, app?, settings?)`; Rust `get_data_connect(&app, config, settings)` |
| `ConnectorConfig`, `CallerSDKType` | done | Rust `ConnectorConfig`, `CallerSdkType` |
| `OperationRef`, `QueryRef`, `MutationRef` | done | `dataConnect.query(name, variables)` and `.mutation(...)`; Rust has no shared base type |
| `OperationResult`, `QueryResult` | done | `data` and `source` |
| `DataSource`, `QueryFetchPolicy` | done | |
| `CacheSettings`, `CacheStorage` | done | |
| `DataConnectError`, `DataConnectErrorCode` | done | Rust has the codes as constants |
| `DataConnectOperationError`, `DataConnectOperationFailureResponse`, `DataConnectOperationFailureResponseErrorInfo` | done | Rust: `error.response` of a `data-connect/partial-error` |
| `DataConnectFieldPathSegment`, `DataConnectListIndexPathSegment` | done | a string and a number; Rust `PathSegment` |
| `Optional`, `OptionalState`, `AnyValue`, `Timestamp` | done | |
| `Serializer`, `Deserializer`, `defaultSerializer`, `emptySerializer`, `listSerializer`, `listDeserializer`, `nativeToJson`, `nativeFromJson` | done | Rust uses serde; `values::int64` writes an `i64` as a string |

## Behavior

- **Operations** are a POST, or go over the live stream while one is connected. They time out after 60 seconds with `core/timeout`.
- **Live queries.** All of a client's live queries share one WebSocket, and equal queries share one subscription. The socket closes when nothing uses it. When it is lost it reconnects after 1 second, then doubling to 30; after 10 failed tries the queries fail with `core/network`. A mutation in flight when the socket drops fails with `core/network`, because it may or may not have run. A query is sent again.
- **Errors.** `data-connect/unauthorized` follows one retry with a refreshed ID token. An answer with `errors` is `data-connect/partial-error`; a live query reports it and goes on. Data or variables of the wrong shape are `data-connect/codec-failed`.
- **Users.** A refreshed token is sent on the open socket. Another user means another connection and another cache.
- **Cache.** Off unless `cache` is set. It stores answers by query and shares the entities the server names between them, so a query that changes a movie updates every live query showing it. `preferCache` uses an answer until the server's `ttl` (or `maxAge`) is past, `cacheOnly` uses any age and fails with `data-connect/cache-miss`, and `serverOnly` skips it. Persistent storage is NSH's app storage, kept under 512 KB per user by dropping the queries read longest ago. On the web the default is memory.
- **Emulator.** `connectDataConnectEmulator(dataConnect, host, port)`; Rust `use_data_connect_emulator`. The one in `emulator/dataconnect` starts with `start.sh`.

The entity cache differs from FlutterFire's in one way: there, a query that reads fewer fields of an entity drops the others for every query. Here they stay.

## Not verified

- Production Data Connect: no real project is used.
- Live queries on the web, iOS and Android: the code compiles for them, and no test opens a stream there.
- The server's cache hints: the entity paths and `ttl` come from the vectors, not from a server.
