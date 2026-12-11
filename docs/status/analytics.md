# Analytics

The TSX client is `tsx/analytics` and the Rust client is
`crates/nsh-firebase-analytics`. Both have the same calls, names and error codes.

## Which client answers

`getAnalytics(app)` calls the Firebase SDK. Where no SDK is linked every call
rejects `core/unavailable`.

On Linux, Windows, macOS and the web, pass a `transport`, `mp` (Measurement
Protocol) or `collector` config in TSX, or build an `Analytics` client in Rust
and register it with `initialize_analytics`. Events then go to a queue that
sends in batches. The Firebase SDK wins over an `mp` config in TSX, and over
any registered client in Rust, when a native module or a protocol 2 host lists
analytics. Set `forcePure` in TSX to keep the Measurement Protocol, or call the
Rust `Analytics` client directly.

## The queue

- The client id, user id, user properties, default parameters, consent, the
  collection toggle, the session and unsent events are kept in the app's storage
  and come back after a restart.
- A batch goes out when it is full, after `flushIntervalMs`, when the app goes
  to the background, or on `flush()`. A failed batch is retried with backoff.
  An app that stops between sending a batch and saving the queue sends that
  batch again.
- Measurement Protocol events carry `session_id`, `engagement_time_msec` and,
  after `setDebugViewEnabled(true)`, `debug_mode`. A session ends after 30
  minutes without an event unless `setSessionTimeoutDuration` changes that.
- While consent is denied or collection is off, new events are dropped and
  counted and nothing is sent.

## Parity

| API | Decision | Note |
| --- | --- | --- |
| `getAnalytics`, `initializeAnalytics`, `isSupported`, `SDK_VERSION` | done |  |
| `logEvent`, `logScreenView` | done | `items` takes a list of flat objects. |
| `logAddPaymentInfo`, `logAddShippingInfo`, `logAddToCart`, `logAddToWishlist`, `logAppOpen`, `logBeginCheckout`, `logCampaignDetails`, `logEarnVirtualCurrency`, `logGenerateLead`, `logJoinGroup`, `logLevelEnd`, `logLevelStart`, `logLevelUp`, `logLogin`, `logPostScore`, `logPurchase`, `logRefund`, `logRemoveFromCart`, `logSearch`, `logSelectContent`, `logSelectItem`, `logSelectPromotion`, `logSetCheckoutOption`, `logShare`, `logSignUp`, `logSpendVirtualCurrency`, `logTutorialBegin`, `logTutorialComplete`, `logUnlockAchievement`, `logViewCart`, `logViewItem`, `logViewItemList`, `logViewPromotion`, `logViewSearchResults` | done | Required parameters are checked, and a `value` needs a `currency`. |
| `logTransaction` | done | Needs the Firebase SDK; `core/unavailable` elsewhere. |
| `initiateOnDeviceConversionMeasurementWithEmailAddress`, `initiateOnDeviceConversionMeasurementWithHashedEmailAddress`, `initiateOnDeviceConversionMeasurementWithHashedPhoneNumber`, `initiateOnDeviceConversionMeasurementWithPhoneNumber` | done | iOS. The phone number is checked as E.164 first. |
| `setUserId`, `setUserProperty`, `setUserProperties`, `setConsent`, `setDefaultEventParameters`, `setAnalyticsCollectionEnabled`, `setSessionTimeoutDuration`, `resetAnalyticsData` | done |  |
| `getAppInstanceId`, `getSessionId` | done | The queue answers with its client id and session id. |
| `getGoogleAnalyticsClientId` | done | The queue only. The SDKs have no such call. |
| `settings` | excluded | It configures gtag.js, which NSH does not load. |

FlutterFire's `logAdImpression`, `logInAppPurchase` (iOS only) and
`FirebaseAnalyticsObserver` are here too. The observer's `onChange` goes on a
`NavStack`.

## Tests

- `examples/tsx-app/tests/contract/analytics.test.tsx` and
  `crates/nsh-firebase-analytics/tests/wire.rs` check every call against its
  vector.
- `examples/tsx-app/tests/analytics-state.test.tsx` and
  `crates/nsh-firebase-analytics/tests/analytics_ui.rs` check that the
  collector sees one client id across restarts.
- `examples/tsx-app/tests/analytics-events.json` lists the standard events for
  both languages.

Not verified: events in a real Analytics property, which needs a real project,
and `logTransaction` and on-device conversion on a device.
