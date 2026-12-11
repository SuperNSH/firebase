# Portability and crash audit: Linux, Windows, web, macOS

Repo: `this repository` (chore/nsh-0.9, 73c7b44). NSH references are the v0.9.0 tag, extracted to `nsh-v0.9.0`. Read-only: nothing was built or run. "Unverified" marks an inference or knowledge of a vendor SDK that was not checked here.

## 1. Verdict

Today's crates and TSX package link no native SDK on any OS: no build.rs, no native dependency. Nothing found stops Linux or Windows from compiling or linking. The launch claim is unproven: **no CI job launches a packaged app on any OS.**

Four things can take an app down or silently break it now, and one group will once native SDKs are added.

| # | Sev | Where | What happens | Who |
|---|---|---|---|---|
| C1 | critical | `tsx/messaging/index.ts:156` | `messaging.on()` throws synchronously in the pure tier. At module top level this is a bundle Load failure: the app does not start | Linux, Windows, web, macOS, and packaged phones (C2) |
| C2 | critical | `tsx/core/tier.ts:59-60` | Tier is `host.available()`. False in every packaged app; true under any embedding host, including one with no Firebase handlers | all |
| C3 | critical | `crates/nsh-firebase-{analytics,remote-config,app-check}/src/clock.rs:11`, `analytics/src/storage.rs:52`, `installations/src/fid.rs:33` | `SystemTime::now()` panics on wasm32-unknown-unknown; NSH's web profile is `panic = "abort"` (nsh090 `Cargo.toml:767-771`, `crates/nsh-cli/src/rust_app.rs:3848`). `Analytics::new` kills the page | Rust apps on web |
| C4 | critical (once linked) | `native/ios/.../NshFirebase.swift:396,509,558` | Firestore / RemoteConfig / Crashlytics fetched with no `FirebaseApp.app()` check. An unconfigured app raises an NSException, which Swift cannot catch (SDK behaviour, unverified here). Only messaging.token checks (line 125) | iOS, macOS |
| C5 | critical (once linked) | Android Crashlytics startup | Crashlytics refuses to start without `com.google.firebase.crashlytics.mapping_file_id` (unverified SDK behaviour; the host carries a fake one). `nsh package` runs no Gradle plugin, so the nshm must supply it | Android |
| H1 | high | `tsx/analytics/client.ts:44-61` | `getAnalytics()` without a transport throws `core/invalid-argument` in the pure tier; the same line works under a native host | desktop, web |
| H2 | high | `tsx/database/listener.ts:49-97` | Listener dies: see 3.4 | all |
| H3 | high | `NshFirebase.java:63-71,100` | Fake `FirebaseOptions` used when none are given: silent wrong project instead of a coded failure | Android |
| H4 | high | `tsx/firestore/firestore.ts:35,171`, `firestore/src/wire.rs:54`, `tsx/functions/wire.ts:39`, `functions/src/wire.rs:39`, `tsx/analytics/transport.ts:6` | Defaults are 127.0.0.1 emulators. On a real device every call fails `core/network` | all |
| H5 | high | public `Arc<dyn ... + Send + Sync>` listener types, `EngineReconnect` | Touching signals off the engine thread panics: nsh-core `element/reactive.rs:166-171` asserts "no reactive runtime". The types invite it | Rust, all |
| H6 | high | `database/src/push.rs:25,28` | `push_id` is pub. Negative time indexes out of bounds; far-future time hits an assert; either poisons `GENERATOR`, so every later push panics at line 19 | Rust, all |
| M1 | medium | `tsx/monitor/instrument.ts` | `monitor.record` sits inside the try: a throwing listener makes a successful fetch reject and records it twice. `crypto.randomUUID` is absent on plain-http browser origins | all / web |
| M2 | medium | 56 non-test and test `lock().expect` sites in `crates/*/src` | One panic in a user callback poisons the lock and every later call panics. Worst: `database/src/listener.rs:140` holds `cache` while calling the user's listener | Rust |
| M3 | medium | every `fetch` | No timeout. NSH's ureq on Linux/Windows bounds connect (30 s) and headers (60 s), not the body (`nsh-engine/src/net.rs:79-80`) | Linux, Windows |
| M4 | medium | `tsx/core/http.ts:1` | Static `websocket` import, and `connectSocket` has no caller: keeps the websocket feature in every package | all |
| M5 | medium | `.restore()` in `installations:65`, `app-check:38`, `auth:30` | A custom store that rejects gives an unhandled rejection at construction | all |
| M6 | medium | `push.rs:49`, `fid.rs:23-25` | `RandomState` is not an entropy source on wasm (unverified: std there seeds it deterministically) so ids may collide | Rust web |
| L1 | low | `storage/wire.ts` parseListResult | A null item throws an uncoded TypeError | all |

Severity of unhandled rejections: NSH only logs them (`nsh-engine/src/script.rs` set_rejection_handler; `docs/dev/tooling.md:243-247`). They are noise. Uncaught exceptions inside handlers are logged too and the app goes on. Only a module-top-level throw is fatal (`AppErrorKind::Load`). On native, component and task panics are caught (`element/task.rs` `caught`); on web they abort.

## 2. Behaviour per OS

| | Linux | Windows | macOS | Web | Packaged iOS/Android |
|---|---|---|---|---|---|
| Compiles and links today | yes, packaged x64+arm64 | yes, packaged x64+arm64 | yes, packaged arm64+x64 | TSX packaged; Rust type-checked only | packaged, not launched |
| Tier chosen | pure | pure | pure | pure, or native if the page gives `web.host` | **pure** (C2) |
| Messaging, Crashlytics | reject; `on()` throws | same | same | same | same, although the SDK exists |
| Storage | file under XDG_DATA_HOME | %APPDATA% | Application Support | browser | sandbox |
| Secret service needed | no | no | no | no | no |
| TLS | rustls + platform verifier; missing ca-certificates gives a coded failure (unverified) | not examined | browser | platform |
| Paths | the crates open none themselves | same | same | n/a | same |

NSH `Storage` is a plain file, so a headless Linux box without gnome-keyring is fine. Tokens are therefore stored in plaintext. Moving them to the secure-storage sibling introduces the failure: it returns NotAvailable with no Secret Service. Rule if adopted: on NotAvailable keep the session in memory and log the code; never fall back to plaintext silently, never reject sign-in.

## 3. Guards

### 3.1 Tier by product, not by host (C2)

Replace the global decision. The native module, once it is a linked nshm, is the authority; the host channel is one backend.

```ts
export type Product = "messaging" | "analytics" | "crashlytics" | "perf" | "appCheck" | "firestore" | "functions" | "remoteConfig";
export interface NativeBackend { products: ReadonlySet<Product>; call(name: string, data: unknown): Promise<unknown>; post(name: string, data: unknown): void; on(name: string, l: (p: unknown) => void): () => void }
export function createTier(native: NativeBackend | null): FirebaseTier
```

1. Linked nshm present and `available()` true: use its product list. This check is synchronous, so construction stays synchronous.
2. Otherwise `host.available()` **and** the host opted in. Opt in explicitly with `initializeApp(options, { host: true })`, or probe `firebase.core.ping` before the first call. An unknown host must resolve to pure. `host.call` waits up to 30 s for a silent handler, so the probe needs its own 1 s timeout and runs once.
3. Otherwise pure.

A product absent from the set uses pure if it has a pure path, else `core/unavailable`. Add `isSupported(): boolean` to every native-only product in both languages. FlutterFire has the same shape for messaging and analytics (`isSupported()`).

### 3.2 Nothing synchronous throws for platform reasons (C1, H1)

- `messaging.on()` on an unsupported platform returns a no-op unsubscribe and warns once. `PureTier.on` already does this; only the facade throws. Bad arguments still throw.
- `getAnalytics()` never throws for a missing transport. It returns a client that drops events with one warning, `isSupported() === false`, and `flush()` rejects `core/unavailable`.
- Crashlytics `log / setUserId / setAttribute / recordError` **still reject** `core/unavailable` (AGENTS.md: never fake an answer), but add fire-and-forget variants or document `isSupported()`. This is a design choice for the owner.

Test: one headless TSX test that imports every entry point and calls each API at module top level with no host, asserting that the app opens.

### 3.3 Rust on wasm (C3, M6)

- Replace all five sites with `nsh_core::time::unix_ms()`, which auth, database and perf already use.
- `database/src/listener.rs:64` `ThreadReconnect`: delete it, or `#[cfg(not(target_arch = "wasm32"))]`. `EngineReconnect` covers every target.
- Ids: `getrandom` with its wasm backend. Share one helper in core between push ids and FIDs.
- Regression gate, `clippy.toml`:

```toml
disallowed-methods = [
  { path = "std::time::SystemTime::now", reason = "panics on wasm; use nsh_core::time::unix_ms" },
  { path = "std::time::Instant::now", reason = "panics on wasm; use nsh_core::time::now" },
  { path = "std::thread::spawn", reason = "panics on wasm; use the engine's tasks" },
]
```

and crate lints `unwrap_used`, `expect_used`, `panic`, `todo`, `unimplemented`, `indexing_slicing` = warn under `-D warnings`, with `#![cfg_attr(test, allow(...))]`. `clippy --lib --target wasm32` type-checks only; it did not and cannot see C3.

- Locks: `unwrap_or_else(PoisonError::into_inner)` through one helper. Clone the cache and drop the guard before calling the user's listener.
- `push_id`: clamp to `0..=(1 << 48) - 1` before the loop; no assert.
- Engine thread (H5): stream sinks must hop to the engine before writing a Signal. Until that exists, drop `Send + Sync` from the public listener types so misuse fails to compile.

### 3.4 Listener (H2)

Read from `listener.ts:36-97`:

1. `report()` at line 51 is outside the try. A throwing user listener rejects `connect()`, which nobody awaits, and no reconnect is ever scheduled. Inside the try, the throw goes to `lost()`, whose own `report()` throws again: same end. Guard: wrap the listener call, log, continue.
2. Any non-2xx is permanent "revoked" (line 61), including 429, 500, 503. Guard: only 400, 401, 403, 404 revoke; the rest reconnect, honouring Retry-After.
3. No watchdog. Firebase sends keep-alive about every 30 s (unverified); a half-open socket waits forever. Guard: abort and reconnect after 75 s without a byte.

Mirror all three in `listener.rs`.

### 3.5 Timeouts (M3)

One wrapper in `tsx/core/http.ts` and one in Rust core: default 30 s, storage chunks 120 s, SSE none (the watchdog applies). Compose the caller's signal with `AbortSignal.timeout`; on expiry reject with one coded failure (`core/deadline-exceeded` is a proposed new code; add it to both languages). `UploadTask.cancel()` must abort the in-flight request rather than wait for the chunk.

### 3.6 Other

- instrumentFetch: record after the try, swallow listener throws, id from a counter.
- Production URLs by default; emulators only after `connect*Emulator` (H4).
- `setDoc` skips path validation in its native branch (`firestore.ts:63-70`); `addDoc` validates. Validate before the branch in both languages: an invalid path is an uncatchable abort in the iOS SDK.

## 4. Rules for adding native modules

1. **One crate, every target.** It exports the same `#[native_module]` surface everywhere; `mod imp` is picked by cfg, and the last arm is a stub whose functions return `core/unavailable` and whose `available()` is false. Do not use nsh.json `"targets"` to exclude platforms: a static import then fails the bundle on the excluded one.

```rust
#[cfg(target_os = "ios")]      #[path = "apple.rs"]   mod imp;
#[cfg(target_os = "android")]  #[path = "android.rs"] mod imp;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
#[path = "unavailable.rs"]     mod imp;
```

macOS starts as `unavailable` and moves over product by product (see 8).

2. **Dependencies by target**: `[target.'cfg(target_os = "ios")'.dependencies]`. Linux and Windows lockfile builds must not pull objc2 or jni.

3. **build.rs keys on CARGO_CFG_TARGET_OS** (never `cfg!(target_os)`, which is the build machine), exits 0 first on everything else, and never downloads or unwraps off target:

```rust
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os != "ios" && os != "android" { return; }
    if let Err(error) = nsh_native_deps::link_declared() {
        println!("cargo::error=nsh-firebase: {error}");
    }
}
```

`nsh` links the app's crates into a describe program and a headless runner **on the build machine** for every command and target (`docs/dev/tooling.md:1111`). Anything that fails for Linux or Windows there breaks `nsh check` as well as the app. A dynamic macOS framework breaks every `nsh` command on a Mac at dyld; use static xcframeworks. Packages carry no .so or .dll (`website/docs/nshm.md`), so Linux and Windows must link nothing.

4. **Apple exceptions.** Wrap every SDK entry in `objc2::exception::catch` (feature `exception`) or an Objective-C `@try/@catch`, return the exception **name** as `core/host-error` (not its reason, which may hold user data). First check `FirebaseApp.app() != nil`, else `core/not-initialized` (proposed code, here and in rule 6). Never call `FirebaseApp.configure()` without options: it raises when the plist is missing. Exceptions on SDK queues are outside any wrapper, so validate paths, nested arrays, `in` sizes and limits first.
5. **macOS unbundled.** Check `NSBundle.mainBundle.bundleIdentifier` before `UNUserNotificationCenter`; NSH does exactly this (`nsh-platform-apple/src/notifications.rs:494`). Covers `nsh run`, `nsh test`, `cargo test`.
6. **Android.** Catch `Throwable` on every JNI entry and every Task listener (today `catch (Exception)` misses NoClassDefFoundError). Every Rust JNI callback is wrapped in catch_unwind. Remove `defaultOptions()`; no options gives `core/not-initialized`. Ship the crashlytics mapping id as a resource. Check Google Play Services before messaging.
7. **Main thread**: UIKit, notification and permission calls through `run_on_main_thread`; never block it on a Task.
8. **Resolve once.** Each native call owns a one-shot with a deadline; dropped means `core/host-error`.

## 5. What ci.yml proves today

Last green run on master: 48423195777, 26 jobs.

| | Compiles | Links | Unit tests | TSX tests | App launched |
|---|---|---|---|---|---|
| Linux | yes | yes (packaged) | yes | yes, headless | **no** |
| Windows | yes | yes (packaged) | yes | **no** | **no** |
| macOS | yes | yes (packaged) | yes | **no** | **no** |
| Web | type-check | TSX packaged; Rust app **no** | no | no | **no** |
| iOS | type-check | demo + host build | no | no | **no** |
| Android | type-check | demo + host assemble | no | no | **no** |

- "demo" packages only TSX `examples/demo`, on master pushes or manual runs (`ci.yml:184`), so a PR can break Windows packaging unseen. `examples/rust-app` is never packaged.
- `ci-macos.yml` and `device-proofs.yml` launch embedding hosts, are manual, have no liveness assertion (sleep + screenshot, grep with `|| true`), and last ran 2026-11-09 and 2026-11-07.
- `package` and `publish` prove crates.io, not runtime.

Precedents. NSH CI runs `nsh test --target` in real windows on Linux (`nsh090/.github/workflows/linux.yml:157-278`), Windows and macOS; only builds iOS/Android. `starter` runs a `nsh test --target web|macos` matrix. `webgpu` `onscreen.yml` runs `nsh run` under xvfb and waits for a log line. `secure-storage` boots a simulator. **None launches a packaged artifact**, and `nsh test` cannot drive one, so layer B is new work.

## 6. CI launch smoke

### Layer A: dev host, real window, assertions (PRs too)

`examples/tsx-app/tests/smoke.test.tsx`, opening a `Smoke.tsx` that at module top level imports every product, calls `initializeApp` with the fixture options, attaches `messaging.on`, builds analytics, and calls one method of every native-only product, rendering the codes. Assert `id:smoke-ready` and that each native-only code is `core/unavailable`. See it fail once against C1.

```yaml
  smoke:
    strategy:
      fail-fast: false
      matrix:
        include:
          - { os: ubuntu-latest, target: linux }
          - { os: windows-latest, target: windows }
          - { os: macos-15, target: macos }
          - { os: ubuntu-latest, target: web }
    runs-on: ${{ matrix.os }}
    timeout-minutes: 45
    env: { RUST_MIN_STACK: "268435456" }
    steps:
      # checkout, toolchain, nsh install: as the demo job
      - if: matrix.target == 'linux'
        run: sudo apt-get install -y xvfb xauth dbus at-spi2-core   # plus LINUX_PACKAGES
      - if: matrix.target == 'linux'
        working-directory: examples/tsx-app
        run: dbus-run-session -- xvfb-run -a nsh test tests/smoke.test.tsx --target linux
      - if: matrix.target != 'linux'
        working-directory: examples/tsx-app
        run: nsh test tests/smoke.test.tsx --target ${{ matrix.target }}
```

The session bus is required: without one GTK waits on D-Bus autolaunch (NSH linux.yml). Also run the plain headless `nsh test` on Windows and macOS.

iOS: macos-15, pick the newest iPhone from `xcrun simctl list devices available -j`, `simctl boot` + `simctl bootstatus -b`, then `nsh test tests/smoke.test.tsx --target ios`. Android: ubuntu with the KVM udev rule, reactivecircus/android-emulator-runner (api 33, x86_64, as device-proofs.yml), script `nsh test tests/smoke.test.tsx --target android`. Unverified that `nsh test --target ios|android` works on hosted runners: no sibling does it.

### Layer B: the packaged app stays alive

Append to each demo matrix leg after packaging. These scripts are untested sketches (`! grep` does not trip `set -e`, hence the ifs). Contract: launch, wait 20 s, process alive, no `panicked at` / `uncaught exception` / `did not start` in its log. App id is `$ID` from `examples/demo/nsh.json`; log paths from NSH `dev-server-and-debugging.md:258-262`.

```bash
# linux
dbus-run-session -- xvfb-run -a timeout 20 "./$APP/$APP" > run.log 2>&1 || code=$?
[ "${code:-0}" -eq 124 ] || { cat run.log; exit 1; }            # 124: alive at the timeout
cat "$HOME/.local/share/$ID/logs/app.log" >> run.log || true
if grep -E 'panicked at|uncaught exception|did not start' run.log; then exit 1; fi

# macos (run the executable in the bundle, so stderr is ours)
"$APP.app/Contents/MacOS/$EXE" > run.log 2>&1 & pid=$!; sleep 20
kill -0 $pid || { cat run.log; exit 1; }; kill $pid
if grep -E 'panicked at|uncaught exception|did not start' run.log; then exit 1; fi

# ios-simulator
xcrun simctl install booted "$APP.app"
pid=$(xcrun simctl launch booted "$ID" | awk '{print $NF}'); sleep 20
kill -0 "$pid" || exit 1                                 # simulator apps are host processes

# android (package with --abi x86_64)
adb install -r app.apk && adb logcat -c
adb shell monkey -p "$ID" -c android.intent.category.LAUNCHER 1; sleep 20
adb shell pidof "$ID" || { adb logcat -d; exit 1; }
adb logcat -d > logcat.txt
if grep -E "FATAL EXCEPTION|Fatal signal|panicked at" logcat.txt; then exit 1; fi
```

```powershell
# windows
$p = Start-Process -FilePath ".\$App\$App.exe" -PassThru
Start-Sleep 20
if ($p.HasExited) { Get-Content "$env:APPDATA\$Id\logs\app.log"; throw "exited $($p.ExitCode)" }
Stop-Process $p
if (Select-String -Path "$env:APPDATA\$Id\logs\app.log" -Pattern 'panicked at|uncaught exception|did not start') { throw "errors in log" }
```

Web: serve the package, load it in headless Chrome, fail on console errors or a missing `id:page-home`. Do this for a packaged `examples/rust-app` too; it is the only check that catches C3. Rust apps on web need the nsh-testing patch (`../starter/tools/ci/patch-nsh-testing.sh`) only for `nsh test`.

Prove each check can fail: a manual input that packages a bundle throwing at top level, expected red.

Unverified in layer B: package directory and executable names, WebView2 and GPU behaviour on hosted Windows, `xvfb` GL on arm64. `--abi x86_64` is from NSH docs. Open a launch leg as non-blocking for its first run, then make it required.

### Layer C: portability of the native crate

- cross-check gains `x86_64-linux-android`, `x86_64-pc-windows-msvc`, plus `cargo tree --target x86_64-unknown-linux-gnu` and `x86_64-pc-windows-msvc` failing if objc2, jni or nsh-native-deps runtime deps appear.
- Run `nsh check` on `examples/tsx-app` on Linux, Windows and macOS: that exercises the describe program.
- Demo packaging on PRs for linux-x86_64, windows-x86_64 and web.

## 7. Order

1. Guards for C1, C2, H1, H2, C3 and the clippy gate (no native work needed).
2. Layer A on linux, windows, macos, web; then layer B on the same. **Before** any native module lands, so a regression is attributable.
3. The native crate as stubs only on all targets, CI green, then iOS and Android bodies.
4. iOS and Android launch legs, required before release.

## 8. Open questions

- macOS native products: Firebase on macOS needs a signed keychain entitlement for Auth and Installations (errSecMissingEntitlement on an ad hoc build; unverified). Stay pure on macOS first.
- Whether telemetry calls (Crashlytics) on unsupported platforms reject or no-op.
- Turning `tsx/` into a Rust nshm makes every TSX consumer need a Rust toolchain. A separate opt-in native crate avoids that.
