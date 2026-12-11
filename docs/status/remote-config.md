# Remote Config status

`tsx/remote-config` and `crates/nsh-firebase-remote-config`. Both hold the same codes and behavior.

## What works

| Area | TSX | Rust |
|---|---|---|
| The client | `getRemoteConfig(app, options)` | `get_remote_config(&app)`, `get_remote_config_with(&app, &options)` |
| Fetch and activate | `fetchConfig`, `activate`, `fetchAndActivate` | `fetch`, `activate`, `fetch_and_activate` |
| Values | `getValue`, `getString`, `getBoolean`, `getNumber`, `getAll` | the same in snake case |
| Settings and defaults | `settings`, `setConfigSettings`, `defaultConfig`, `setDefaults` | `set_config_settings`, `set_defaults` |
| Realtime updates | `onConfigUpdate` | `on_config_update` |
| Custom signals | `setCustomSignals` | `set_custom_signals` |

With a native SDK every call goes to it, and reads that answer at once show what it last reported. Elsewhere the package uses the Remote Config client REST service, and the app's nsh.json must grant `firebaseinstallations.googleapis.com`, `firebaseremoteconfig.googleapis.com` and, for updates, `firebaseremoteconfigrealtime.googleapis.com`.

A fetch within the minimum interval, twelve hours by default, sends nothing. A 304 keeps the config and renews its age. After a 429, 500, 502, 503 or 504, fetches fail with `remote-config/throttled` and send nothing until the backoff or the service's `Retry-After` ends. The fetched and active config, the signals and the backoff are kept in the app's storage.

An invalidation on the update stream fetches the new template and gives observers the keys that differ from the active config; the app then calls `activate`. A lost stream reconnects. After eight failed connections observers get `remote-config/stream-error`.

`templateId` and `initialFetchResponse` use the REST client even where there is a native SDK. `RemoteConfig` with a `Transport` still reads a Remote Config template, for an app that fetches one from its own backend.

## Parity

| Name | State | Note |
|---|---|---|
| `getRemoteConfig`, `isSupported`, `ensureInitialized`, `SDK_VERSION` | done | |
| `fetchConfig`, `activate`, `fetchAndActivate`, `reset` | done | |
| `getValue`, `getString`, `getBoolean`, `getNumber`, `getAll` | done | |
| `onConfigUpdate` | done | The stream stays open while the app is in the background. |
| `setCustomSignals`, `setLogLevel` | done | |
| `setDefaultsFromResource` | done | Only with a native SDK; elsewhere it fails with `core/unavailable`. |
| `LastFetchStatus`, `ValueSource` | done | |

Two things the REST client does not do. It sends no app version, which NSH does not expose, so conditions on it do not match. It does not report A/B experiments to Analytics.

## Verified how

Tests run in CI's `fast.yml` against a scripted network, a scripted stream and a fake native module. No test contacts Google's service, and no device run is claimed here.
