# Parity

Each product, by tier. "Native" means it goes through the `firebase.*` host handlers that wrap the platform SDK; "pure" means the crates and TSX package do the work over `fetch` or WebSocket. A native-only call in the pure tier rejects with `core/unavailable`.

| Product | Pure tier | Native tier | Notes |
|---|---|---|---|
| Core | Yes | Yes | App registry, options, emulator switches, event bus, tier facade, stable errors. |
| Auth | Yes | No | Identity Toolkit sign-in, refresh, persistence. |
| Realtime Database | Yes | No | REST writes and reads, SSE live listeners. |
| Storage | Yes | No | Resumable uploads, progress, download, metadata, delete. |
| Messaging | No | Yes | FCM tokens, messages and press events need the native SDK. |
| Analytics | Yes | Yes | Pure batching queue; native Analytics is the SDK pipeline. |
| Performance / monitor | Yes | Yes | Pure traces and HTTP metrics; native Performance captures automatically. |
| Firestore | Yes | No | REST document CRUD and structured queries. |
| Remote Config | Yes | No | Defaults, typed gets, template parsing, fetch and activate. |
| Crashlytics | No | Yes | Crash reporting has no honest pure-tier path; the facade rejects. |
| Installations | Yes | No | Local FID and the register / auth-token flows. |
| App Check | Yes | Yes | Debug-token exchange in the pure tier; native token through the handler. |
| Functions | Yes | Yes | Callable protocol over REST; native routing where the host provides it. |

Platform-specific gaps are listed in `status/` and verified by the evidence in `evidence/`. The table says what the code does, not what a real device has been observed doing; read `STATUS.md` for that distinction.
