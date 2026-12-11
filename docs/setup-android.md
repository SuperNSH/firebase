# Android setup

Read [setup.md](setup.md) first: it covers the dependencies, `useNative`, the `nsh-firebase` command and the network grants. This page covers what is particular to Android.

## The bridge library

`nsh-firebase-native` ships its Java side as `crates/nsh-firebase-native/android/nsh-firebase-bridge.aar`, which the crate's `package.metadata.nsh.android.libraries` hands to `nsh package`. The file is built, not checked in, so build it once in the clone. It needs JDK 17 and Gradle 9.3.1 with the Android SDK:

```sh
nsh-firebase/scripts/native/build-aar.sh
```

The library is `native/android/bridge`: a dispatcher and one handler class per product, every Firebase artifact `compileOnly`, minSdk 26. It carries no Firebase code of its own; the app's vendored libraries supply it.

## The Firebase libraries

`nsh-firebase setup` downloads the Firebase artifacts for the chosen features, with their dependencies, into `android/maven` in the app and records them in `nsh.json`. Play Services Base and Firebase Installations are always added. The versions come from Firebase BoM 35.1.0, for example firebase-messaging 26.0.1, firebase-analytics 24.0.0, firebase-crashlytics 21.0.1 and firebase-crashlytics-ndk 21.0.1. Set `crashlytics_ndk_enabled` to `false` in `firebase.json` to leave the NDK library out. `nsh-firebase check` names any library that is missing; running `setup` again after a feature change adds and removes the managed ones and keeps libraries the app vendored itself.

Without the libraries the app still packages and runs. The module reports no products and the pure clients answer.

## The config

`nsh-firebase setup` writes the values of `google-services.json` to `android/res/values/nsh_firebase.xml` in the app, as the google-services Gradle plugin would. The package name in the file must match the app's id. Flags from `firebase.json` go to `android/res/values/nsh_firebase_flags.xml` and to `android.application` metadata in `nsh.json`.

## Push

The bridge library's manifest declares the FCM service, its receiver and `POST_NOTIFICATIONS`, and the library creates its default notification channel before it shows the first notification. A message that arrives while the app's process is dead is stored and delivered at the next start: NSH can only load the app through its view, so no handler runs in the background. On Android 13 and later, `requestPermission` asks for `POST_NOTIFICATIONS`.

## Crashlytics

Crashlytics refuses to start without a build id, which the Crashlytics Gradle plugin normally writes. `nsh package` runs no Gradle plugins, so the bridge library carries a fixed id (`com.google.firebase.crashlytics.mapping_file_id`, all zeros). It is the same for every build, so Crashlytics cannot use it to tell builds apart. Native symbols go up with:

```sh
nsh-firebase upload-symbols android --app-id 1:1234567890:android:0123456789abcdef --symbols symbols
```

`symbols` is the directory `nsh package` writes, holding `<abi>/libnsh.so`. The command runs the Firebase CLI (`firebase crashlytics:symbols:upload`), which must be installed and signed in.

## Performance

Automatic HTTP traces on Android come from Google's Gradle bytecode plugin, which `nsh package` does not run. Traces and HTTP metrics the app records itself are sent.

## Phone Number Verification and sign-in

`phone-number-verification` adds firebase-pnv 17.0.0. `auth-ui` adds Credential Manager and Play Games Services v2 for the Google and Play Games sheets. `phone-auth` adds firebase-auth for SMS verification; as for any Android app, phone sign-in needs the signing certificate's SHA fingerprint in the Firebase console.

## Embedding hosts

`examples/host-android` is a Gradle app that embeds NSH and answers the `firebase.*` calls with `native/android` instead of the module. It is kept for hosts written against 0.2.0. Its fixture `fixtures/google-services.json` is fake: project `demo-nsh`, package `dev.nsh.firebase.host`. Never replace it with a real one.
