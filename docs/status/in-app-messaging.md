# In-App Messaging status

In-App Messaging is `tsx/in-app-messaging` and `crates/nsh-firebase-in-app-messaging`. Google ships it for iOS and Android only. Everywhere else, and without a native module that lists `inAppMessaging`, every call fails with `core/unavailable` and every subscription does nothing.

`isSupported()` tells what is known now. In an embedding host it is false until the first native call has asked the host.

## What works

| Area | TSX | Rust |
|---|---|---|
| Client | `getInAppMessaging()` | `InAppMessaging` |
| Control | `triggerEvent`, `setSuppressed`, `setDataCollectionEnabled`, `status` | the same in snake case |
| Events | `onMessageClicked`, `onMessageImpression`, `onMessageDismissed`, `onMessageDisplayError` | the same in snake case |
| The app's own display | `setCustomDisplayEnabled`, `onMessageDisplay` | the same in snake case |

`onMessageDisplay` gives an `InAppMessage`. Report what happened to it with `impress`, then one of `click`, `dismiss` and `reportError`; a second end is ignored. Its content is the JSON the native side sends: `campaign`, `messageType`, `title`, `body`, `imageUrl`, `landscapeImageUrl`, `backgroundHexColor`, `action`, `primaryAction`, `secondaryAction` and `data`.

## Parity with React Native Firebase

| Name | State | Note |
|---|---|---|
| `getInAppMessaging`, `SDK_VERSION` | done | |
| `isMessagesDisplaySuppressed`, `isAutomaticDataCollectionEnabled` | done | Promises here. In Rust, fields of `status()`. |
| `setMessagesDisplaySuppressed`, `setAutomaticDataCollectionEnabled` | done | `set_suppressed` and `set_data_collection_enabled` in Rust. |
| `triggerEvent` | done | |

The events and the app's own display come from FlutterFire.

## Limits

The tests use a fake native module. No campaign has been shown by the SDK.
