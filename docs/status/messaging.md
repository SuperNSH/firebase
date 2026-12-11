# Cloud Messaging status

Messaging is `tsx/messaging` and `crates/nsh-firebase-messaging`. Both are clients: the SDK work is done by the native module (`useNative` / `set_default_host`) or an embedding host. Without one, every call fails with `core/unavailable` and every subscription does nothing.

## What works

| Area | TSX | Rust |
|---|---|---|
| Client | `getMessaging()` | `get_messaging()`, `Messaging::new(host)` |
| Is there an FCM service | `isSupported()` | `is_supported()` |
| Token | `token({ senderId? })`, `deleteToken`, `onTokenRefresh` | `token`, `token_with`, `delete_token`, `on_token_refresh` |
| Installation ID registration | `register`, `unregister`, `onRegistered`, `onUnregistered` | the same in snake case |
| Permission | `permission`, `hasPermission`, `getNotificationSettings`, `requestPermission`, `requestNotificationSettings` | the same in snake case |
| Messages | `onMessage`, `onNotificationOpenedApp`, `getInitialNotification`, `onDeletedMessages` | the same in snake case |
| Background messages | `setBackgroundMessageHandler` | `set_background_message_handler` |
| Topics | `subscribe`, `unsubscribe` | the same |
| APNs | `registerDeviceForRemoteMessages`, `getAPNSToken`, `setAPNSToken` | `register_device_for_remote_messages`, `get_apns_token`, `set_apns_token` |
| Notifications | `show`, `close`, `setBadge`, `createChannel`, `setForegroundNotificationPresentationOptions` | the same in snake case |

TSX also exports every React Native Firebase function, such as `getToken(messaging)` and `onMessage(messaging, listener)`. The 0.2.0 names, `messaging.on` and `dispatch` in Rust still work.

## Behavior to know

- A topic must match `[a-zA-Z0-9-_.~%]{1,900}`. An empty one is `core/invalid-argument`, another is `messaging/invalid-topic`.
- The background handler may return `"noData"` or `"failed"` (`BackgroundResult` in Rust). Anything else counts as new data, and a handler that throws counts as failed. The system is told only once the handler ends.
- A message that arrives before its listener waits, up to 100 of them, and goes to the first listener.
- `onNotificationOpenedApp` needs the message in the press. A 0.2.0 host sends only an id, which `on("press")` still reports.
- `getDidOpenSettingsForNotification` answers true once for each time the system opened the app's notification settings.
- `onRegistered` gives null when the native side names no installation.
- The registration and settings flags React Native Firebase keeps as plain booleans are promises here, because only the native side knows them.
- The token of an empty refresh is dropped.

## Parity with React Native Firebase

| Name | State | Note |
|---|---|---|
| `getMessaging`, `isSupported`, `SDK_VERSION` | done | One messaging service per app process, as in the SDKs. |
| `getToken`, `deleteToken`, `onTokenRefresh` | done | `token` in Rust. |
| `register`, `unregister`, `onRegistered`, `onUnregistered` | done | |
| `hasPermission`, `requestPermission`, `AuthorizationStatus` | done | On Android the native side asks for the permission; React Native Firebase answers without asking. |
| `onMessage`, `onNotificationOpenedApp`, `getInitialNotification`, `setBackgroundMessageHandler` | done | |
| `onDeletedMessages`, `onMessageSent`, `onSendError` | done | |
| `subscribeToTopic`, `unsubscribeFromTopic` | done | `subscribe` and `unsubscribe` in Rust. |
| `registerDeviceForRemoteMessages`, `unregisterDeviceForRemoteMessages`, `isDeviceRegisteredForRemoteMessages` | done | |
| `getAPNSToken`, `setAPNSToken` | done | `getAPNSToken` is null on Android. |
| `isAutoInitEnabled`, `setAutoInitEnabled` | done | |
| `isDeliveryMetricsExportToBigQueryEnabled`, `experimentalSetDeliveryMetricsExportedToBigQueryEnabled` | done | `set_delivery_metrics_export_to_big_query` in Rust. |
| `isNotificationDelegationEnabled`, `setNotificationDelegationEnabled` | done | The first is false on iOS. |
| `getDidOpenSettingsForNotification`, `setOpenSettingsForNotificationsHandler` | done | |
| `NotificationAndroidPriority`, `NotificationAndroidVisibility` | done | |
| `getIsHeadless` | done | Always false: NSH has no headless start. |
| `sendMessage` | excluded | Google shut down messages from an app to FCM. The call rejects with `core/unavailable`. |

FlutterFire adds `getNotificationSettings` and `setForegroundNotificationPresentationOptions`, which are here under those names. Its `onMessageOpenedApp`, `getInitialMessage` and `onBackgroundMessage` are `onNotificationOpenedApp`, `getInitialNotification` and `setBackgroundMessageHandler`.

## Limits

- The tests use a fake native module. Delivery through FCM or APNs is unverified.
- Web push takes no `vapidKey` or service worker yet; the contract has no field for them.
- While an Android app's process is dead no handler runs. The native side keeps the messages for the next start.
