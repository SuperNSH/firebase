---
title: Platforms and limits
summary: Which code answers each product on each platform, and what is not possible.
---

**Pure** is the HTTP and WebSocket client. **SDK** is Google's SDK through the native module or an embedding host. **Page** is the web page host. A dash means the call fails with `core/unavailable`.

| Product | iOS | Android | macOS | Linux, Windows | Web |
|---|---|---|---|---|---|
| Core, Firestore, Database, Functions, Data Connect, AI | Pure | Pure | Pure | Pure | Pure |
| Auth | Pure, SDK for phone and provider sheets | Pure, SDK for phone and provider sheets | Pure | Pure | Pure, Page for popups and reCAPTCHA |
| Storage | Pure, SDK copies `ph://` files | Pure, SDK copies `content://` files | Pure | Pure | Pure |
| Installations | SDK | SDK | SDK if signed, else Pure | Pure | Pure |
| Remote Config | SDK, else Pure | SDK, else Pure | Pure | Pure | Pure |
| App Check | SDK attestation, custom, debug | SDK attestation | SDK attestation if signed | custom, debug | Page reCAPTCHA, custom, debug |
| Analytics | SDK | SDK | SDK if bundled | Measurement Protocol queue | Page, else queue |
| Performance | SDK | SDK, explicit traces | local records | local records | Page |
| Messaging | SDK | SDK | SDK if signed | — | Page and service worker |
| Crashlytics | SDK | SDK | SDK if bundled | — | — |
| In-App Messaging | SDK | SDK | — | — | — |
| App Distribution | SDK | — | — | — | — |
| Phone Number Verification | — | SDK | — | — | — |

Local records keep the last 500 traces and metrics for a transport you provide.

## Things to know

- On Android no message handler runs while the app's process is dead. Messages are delivered at the next start.
- macOS SDK products need a packaged app. App Check, Installations and Messaging also need a signed one.
- FCM `sendMessage` fails with `core/unavailable` because Google shut the service down.
- There are no Dynamic Links, Imagen or ML model downloader, and no on-device AI.

More: [docs/parity.md](https://github.com/SuperNSH/firebase/blob/master/docs/parity.md) and [docs/STATUS.md](https://github.com/SuperNSH/firebase/blob/master/docs/STATUS.md).
