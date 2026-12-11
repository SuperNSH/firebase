# Installations status

`tsx/installations` and `crates/nsh-firebase-installations`. Both hold the same names, codes and behavior.

## What works

| Area | TSX | Rust |
|---|---|---|
| The instance | `getInstallations(app)` | `get_installations(&app)` |
| Id and token | `getId`, `getToken(installations, forceRefresh)` | `get_id`, `get_token(force_refresh)` |
| Delete | `deleteInstallations` | `delete` |
| Changes of the id | `onIdChange` returns a function that stops it | `on_id_change` returns a `Subscription` |

With a native SDK every call goes to it. Elsewhere the package talks to the Installations REST service, and the app's nsh.json must grant `firebaseinstallations.googleapis.com`.

Calls made at the same time share one registration and one token refresh, and all get its result. A request that fails with a 5xx status is sent once more. A token refresh the service answers with 401 or 404 drops the installation and registers a new one. `deleteInstallations` treats 401 and 404 as already deleted, and fails with `installations/delete-pending-registration` while a registration is running.

The id comes from the system's random numbers. If the store fails, the installation lasts until the app ends and a warning is logged.

A 0.2.0 native host has no delete handler. Deleting there fails with `core/unavailable`, because deleting the package's own installation would leave the host's in place.

## Parity

| Name | State | Note |
|---|---|---|
| `getInstallations`, `getId`, `getToken`, `deleteInstallations` | done | |
| `onIdChange` | done | On a native host it follows the host's `firebase.installations.idChanged` event. |
| `SDK_VERSION` | done | |

## Verified how

Tests run in CI's `fast.yml` against a scripted network and a fake native module. No test contacts Google's service, and no device run is claimed here.
