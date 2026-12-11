# Firebase on the web

A TSX or Rust app published with `nsh package --target web` runs the pure products (Auth over REST, Firestore, Realtime Database, Storage, Functions, Remote Config, Installations, App Check with custom or debug providers) with no extra setup. A few products only exist in Google's browser SDK or need a browser window. Those come from a page host: `web/nsh-firebase-host.js`, a module the page runs next to the app ([NSH: the host's functions](https://nsh.dev/docs/web#the-hosts-functions)).

Without the page host those calls fail with `core/unavailable`. Nothing is faked.

| Wire name | What the page host does |
|---|---|
| `firebase.core.capabilities` | Answers `protocol: 2`, `platform: "web"`, the products this browser can run (`analytics`, `perf`, and `messaging` when it has service workers, notifications and push), and the features `session` and `recaptcha` |
| `firebase.core.configure`, `setAutomaticDataCollectionEnabled` | Keeps the app's options. firebase-js-sdk is initialized with them the first time a product needs it |
| `firebase.analytics.*` | Google Analytics through firebase-js-sdk, no Measurement Protocol secret. `setConsent` is applied before `initializeAnalytics` when it comes first |
| `firebase.perf.*` | Traces, collection and instrumentation toggles |
| `firebase.messaging.*` | Tokens, permission, foreground messages as `firebase.messaging.message` events, notifications and the app badge. Needs a service worker you serve (below). Topic subscription is `core/unavailable`: on the web your server subscribes the token |
| `firebase.auth.recaptcha` | A reCAPTCHA token: Enterprise when `enterprise` is set, v3 when an `action` is given, otherwise an invisible v2 widget (phone sign-in, App Check's reCAPTCHA provider) |
| `firebase.auth.openSession` | A popup window, described below |
| any other name | Rejects at once with `core/host-error` (`the page host handles no <name>`) |

firebase-js-sdk 13.5.0 is pinned and imported from `https://www.gstatic.com/firebasejs/13.5.0/`, one module per product, only when a call needs it. If Google's hosts are blocked the app still starts, and the calls that needed the SDK fail with `core/unavailable`. The next call tries the import again.

## Setup

Copy `web/nsh-firebase-host.js` into your app's directory, or let `nsh-firebase setup --web-host <path to web/nsh-firebase-host.js>` copy it and write the `web` settings below. `nsh package` refuses a `web.host` outside the directory that holds `nsh.json`, symbolic links included.

```json
{
  "capabilities": {
    "host": ["firebase.*"]
  },
  "web": {
    "host": "./nsh-firebase-host.js",
    "connect": [
      "*.googleapis.com",
      "www.google-analytics.com",
      "*.google-analytics.com",
      "www.googletagmanager.com",
      "www.gstatic.com",
      "www.google.com"
    ]
  }
}
```

`capabilities.host` lets the app call the host. `web.connect` adds the hosts that firebase-js-sdk itself contacts to the page's `connect-src`. Keep only what you use: Analytics needs the `google-analytics.com` and `googletagmanager.com` entries, Performance and Messaging need `*.googleapis.com`, reCAPTCHA needs `www.google.com` and `www.gstatic.com`.

The default `createHost(player)` runs everything with defaults. To pass settings, or to answer your own host names next to Firebase's, write your own host module and compose `firebaseHost(player, options)`. A host module is shipped as it is, so it must import other code by absolute URL. Serve `nsh-firebase-host.js` yourself and import it from there, or paste its code into your module.

```js
import { firebaseHost } from "https://app.example.com/nsh-firebase-host.js";

export function createHost(player) {
  const firebase = firebaseHost(player, {
    analytics: { config: { send_page_view: false } },
    performance: { instrumentationEnabled: false },
    messaging: { vapidKey: "<your public VAPID key>", serviceWorker: "/firebase-messaging-sw.js" },
  });
  return {
    call(name, args) {
      if (firebase.handles(name)) return firebase.call(name, args);
      if (name === "user.info") return { name: "Ada" };
      throw new Error(`no host function ${name}`);
    },
  };
}
```

| Option | Passed to |
|---|---|
| `config` | Firebase options to use before the app calls `firebase.core.configure` |
| `analytics` | `initializeAnalytics(app, settings)` |
| `performance` | `initializePerformance(app, settings)` |
| `messaging.vapidKey` | `getToken`. Without it the SDK's default key is used |
| `messaging.serviceWorker`, `messaging.scope` | The service worker registration. Defaults: `/firebase-messaging-sw.js` and `/firebase-cloud-messaging-push-scope`, the SDK's own |

## Content-Security-Policy

`nsh package` writes only `connect-src`. If your server sends a stricter policy, it must also allow:

| Directive | Sources | For |
|---|---|---|
| `script-src` | `https://www.gstatic.com` | firebase-js-sdk modules |
| `script-src` | `https://www.googletagmanager.com` | Analytics (gtag.js) |
| `script-src`, `frame-src` | `https://www.google.com/recaptcha/`, `https://www.gstatic.com/recaptcha/` | reCAPTCHA |
| `connect-src` | the `web.connect` hosts above | SDK requests |
| `worker-src` | `'self'` | the messaging service worker |

Do not send `Cross-Origin-Opener-Policy: same-origin` on the app's page. It cuts the link to the sign-in popup, so the host sees the window as closed at once and every popup sign-in ends with `core/cancelled`. `same-origin-allow-popups` works.

## Messaging service worker

`nsh package` adds no service worker. Serve `firebase-messaging-sw.js` at the site root yourself (or set `messaging.serviceWorker`), using the same SDK version as the host:

```js
importScripts("https://www.gstatic.com/firebasejs/13.5.0/firebase-app-compat.js");
importScripts("https://www.gstatic.com/firebasejs/13.5.0/firebase-messaging-compat.js");

firebase.initializeApp({
  apiKey: "<apiKey>",
  appId: "<appId>",
  projectId: "<projectId>",
  messagingSenderId: "<messagingSenderId>",
});
firebase.messaging();
```

Without it `firebase.messaging.token` and `registerForRemoteMessages` fail with `messaging/unregistered`. Background messages are shown by the service worker. The app hears foreground messages only, as `firebase.messaging.message`.

## Popup sign-in

`signInWithPopup`, `linkWithPopup` and `reauthenticateWithPopup` (Rust: `sign_in_with_provider`, `link_with_provider`, `reauthenticate_with_provider`) work like this on the web:

1. The library posts `accounts:createAuthUri` with the provider, its scopes and custom parameters, and `continueUri` set to `<page origin>/__/nsh-firebase/callback`.
2. It calls `firebase.auth.openSession` with the returned `authUri` and that callback URL. The page host opens a popup. When the popup comes back to the page's origin under the callback URL, the host reads the address, closes the window and answers `{ url }`.
3. The library posts `accounts:signInWithIdp` with that URL as `requestUri` and the `sessionId` from step 1. A link sends the user's ID token. A reauthentication sends `autoCreate: false`.

firebase-js-sdk never signs in. It cannot create a second account before a link, and it never holds the app's session.

`signInWithRedirect`, `linkWithRedirect` and `reauthenticateWithRedirect` run the same popup: a full-page redirect would restart the app. `getRedirectResult` resolves `null`.

| Outcome | Code |
|---|---|
| The browser blocked the window | `auth/popup-blocked` |
| The user closed the window | `core/cancelled` |
| A second sign-in started | the first ends with `core/cancelled` |
| No answer in 300 s | `core/timeout` |
| No page host, or a page without windows | `core/unavailable` |
| The app has no page address (embedded in an iframe without one) | `auth/missing-continue-uri` |

Before it works in production:

- Add the app's domain to Firebase Authentication's authorized domains.
- Register `https://<your app's origin>/__/nsh-firebase/callback` as a redirect URI with each identity provider (for Google, in the OAuth client's authorized redirect URIs).
- Serve something at that path. The SPA rewrite that serves `index.html` for unknown paths is enough. The app may start in the popup for a moment before the host closes it; a small static page at that path avoids it.

The popup is opened from the call, not from a click handler, so browsers that require a user gesture for popups may block it. Start the sign-in from a press.

The popup flow uses the default Firebase app: `getApp()` in TSX, `get_app(DEFAULT_APP)` in Rust. In Rust the returned window is an `AuthCredential::Idp(IdpResponse)`; `web::popup_response(&auth, &provider)` runs steps 1 and 2 on their own.

## Tests

| Test | What it checks |
|---|---|
| `examples/tsx-app/tests/web-popup.test.tsx` | The TSX popup flow against a scripted host: request bodies, link and reauthentication, redirect forms, `core/cancelled`, `auth/popup-blocked`, no host |
| `web/host.test.tsx` (`cd web && nsh test host.test.tsx`) | The host module under `nsh test`, which has no browser: capabilities, unknown names rejected at once, configure, products failing with `core/unavailable` |
| `scripts/launch/web-host.sh <site> <log> <result.json>` | The packaged `web/` probe in headless Chrome with `www.gstatic.com` and `www.google.com` unreachable: capabilities list the products, an unknown name rejects at once, a popup that returns resolves, a popup that closes itself gives `core/cancelled`, Analytics fails with `core/unavailable`, and the app stays alive |
| `crates/nsh-firebase-auth/tests/web_popup.rs` | The Rust popup flow on a headless web page with a scripted host: the same cases as `web-popup.test.tsx` (Rust has no separate Redirect functions) |
| `nsh-firebase-auth` unit tests in `src/web/mod.rs` | The callback URL and the `signInWithIdp` body |
