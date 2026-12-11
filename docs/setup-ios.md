# iOS and macOS setup

Read [setup.md](setup.md) first: it covers the dependencies, `useNative`, the `nsh-firebase` command and the network grants. This page covers what is particular to Apple targets.

## The Apple archives

`nsh-firebase-native` links the Firebase Apple SDK (firebase-ios-sdk 13.1.1) as static archives, one set per target: `aarch64-apple-ios`, `aarch64-apple-ios-sim`, `aarch64-apple-darwin` and `x86_64-apple-darwin`. Its build script looks for them in `~/Library/Caches/nsh-firebase/apple/<version>/<target>`, where `<version>` is the line in `crates/nsh-firebase-native/apple.version`, or in `$NSH_FIREBASE_APPLE_DIR/<target>` when that variable is set.

No prebuilt archives are published yet (`crates/nsh-firebase-native/apple.lock.json` lists none), so build them from the clone. This needs macOS with Xcode, `jq`, and network access for SwiftPM's first resolve, which downloads several hundred MB.

```sh
cd my-app
nsh-firebase setup --build-apple
```

`--build-apple` runs `scripts/native/build-apple.sh` from the clone the app's `nsh-firebase-native` path points into, once per Apple target; `--target aarch64-apple-ios-sim` limits it to one. The script can also run on its own:

```sh
nsh-firebase/scripts/native/build-apple.sh aarch64-apple-ios-sim
```

It builds the `NshFirebaseNative` product of `native/ios/NshFirebase` with `xcodebuild`, turns each target's object file into a static library, adds Google's prebuilt Analytics binaries, and writes the set into the cache directory above. A macOS set holds only the four products Google ships for macOS: Analytics, App Check, Crashlytics and Messaging.

Without archives the crate still builds. It prints `no Firebase archives for <target>` as a warning and the module reports no products, so the app runs on the pure clients. Set `NSH_FIREBASE_REQUIRE_NATIVE=1` to turn that warning into a build error on iOS; a release build should.

## What the build adds to the app

- `FirebaseAppDelegateProxyEnabled = false` in Info.plist, from the crate's own `package.metadata.nsh`. The module wires the APNs token and notification delegates itself, so nothing swizzles.
- `NSHFirebaseOptions` in Info.plist, written into `nsh.json` by `nsh-firebase setup` from `GoogleService-Info.plist`. The module configures the SDK from it; the plist file itself is not bundled.
- The frameworks each product needs (DeviceCheck for App Check, AuthenticationServices for App Distribution and the sign-in sheets, GameKit for Game Center), linked by the build script for the chosen features only.

## Push

Messaging needs the Push Notifications capability: an `aps-environment` entitlement in the provisioning profile, and an APNs key uploaded to the Firebase console. Neither comes from this repository. On the simulator a token request fails without a real project; `xcrun simctl push` can still deliver a payload to test the message path.

## Phone sign-in

With `phone-auth`, `nsh-firebase setup` adds the URL scheme Firebase returns to after a reCAPTCHA check (built from the app id) to `schemes` in `nsh.json`. `nsh-firebase check` reports it when it is missing.

## Crashlytics symbols

`nsh package` strips the Apple runner, so a stack trace from a normal package shows addresses for Rust frames. To keep names, package with symbols and upload them:

```sh
CARGO_PROFILE_RUNNER_STRIP=false CARGO_PROFILE_RUNNER_DEBUG=line-tables-only nsh package App.tsx --target ios --out out
nsh-firebase upload-symbols ios --app out/MyApp.app --plist GoogleService-Info.plist
```

`upload-symbols ios` runs `dsymutil` on the app's executable and sends the result with Google's `upload-symbols` tool, which it downloads and checks by hash. Whether Crashlytics then shows Rust function names has not been checked against a real project.

## macOS

The macOS slices carry Analytics, App Check, Crashlytics, Messaging and Installations. Performance, In-App Messaging, App Distribution and Remote Config's SDK have no macOS build from Google; Remote Config uses the pure client there.

- An app run outside a bundle (`nsh dev`, a bare binary) reports no products, so nothing reaches an SDK that expects a bundle.
- App Check, Installations and Messaging keep their state in the data protection keychain, which needs a signed app with `keychain-access-groups`. An unsigned app lists only Analytics and Crashlytics; the rest use the pure clients or fail with `core/unavailable`.
- APNs on macOS needs the same push entitlement as on iOS.

CI has no signing identity, so the signed macOS case is unverified.

## Catalyst

NSH packages no Catalyst app. A Catalyst build of the crate gets no products.

## Embedding hosts

`examples/host-ios` is an Xcode app that embeds NSH and answers the `firebase.*` calls with `native/ios/NshFirebase` instead of the module. It is kept for hosts written against 0.2.0. Build it with `xcodegen generate` and `xcodebuild` from its directory; `project.yml` names the NSH embedding framework it expects. Its fixture `fixtures/GoogleService-Info.plist` is fake: project `demo-nsh`, API key `AIzaSyFAKE-nsh-firebase-demo-0000000000`. Never replace it with a real one.
