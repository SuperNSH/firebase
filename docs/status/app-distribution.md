# App Distribution status

App Distribution is `tsx/app-distribution` and `crates/nsh-firebase-app-distribution`. React Native Firebase supports it on iOS only, and so does this package. Everywhere else, and without a native module that lists `appDistribution`, every call fails with `core/unavailable`.

`isSupported()` tells what is known now. In an embedding host it is false until the first native call has asked the host.

## Parity with React Native Firebase

| Name | State | Note |
|---|---|---|
| `getAppDistribution`, `SDK_VERSION` | done | `AppDistribution` in Rust. |
| `isTesterSignedIn`, `signInTester`, `signOutTester` | done | Signing in has no time limit: the system's browser sheet ends it. |
| `checkForUpdate` | done | Null (`None` in Rust) when there is no newer release. React Native Firebase rejects then. |

FlutterFire has no App Distribution.

## Limits

The tests use a fake native module. No tester has signed in.
