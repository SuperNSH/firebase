#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
failed=0

expect() {
  local wanted=$1 title=$2 got=pass
  shift 2
  "$@" > "$work/out" 2>&1 || got=fail
  if [ "$got" = "$wanted" ]; then
    echo "ok: $title"
  else
    echo "FAILED: $title: wanted $wanted, got $got" >&2
    tail -40 "$work/out" >&2
    failed=1
  fi
}

native='{
  "os": "android",
  "available": true,
  "configured": true,
  "capabilities": {"protocol": 2, "products": ["installations", "analytics", "crashlytics", "messaging"], "features": []},
  "beforeConfigure": {"code": "core/not-configured"},
  "configureIncomplete": {"code": "core/invalid-argument"},
  "configure": {"value": {"configured": true}},
  "configureAgain": {"value": {"configured": true}},
  "configureOther": {"code": "core/config-mismatch"},
  "native": {"value": {"products": ["installations", "analytics", "crashlytics", "messaging"]}},
  "fid": {"value": {"id": "abcdefghijklmnopqrstuv"}},
  "permission": {"value": {"permission": "default"}},
  "crashed": {"value": {"crashed": false}},
  "analytics": {"value": {"id": "0123456789abcdef"}},
  "calls": {
    "auth": {
      "firebase.auth.openSession": {"code": "core/invalid-argument"},
      "firebase.auth.verifyPhone": {"code": "auth/invalid-phone-number"}
    },
    "perf": {"firebase.perf.startTrace": {"code": "core/unavailable"}}
  },
  "secure": {
    "set": {"value": {}},
    "get": {"value": {"value": "kept"}},
    "delete": {"value": {}},
    "gone": {"value": {"value": null}}
  },
  "stream": {"http": "opened 204", "socket": "opened 101"},
  "extras": {"copyUri": {"copied": {"size": 3}}},
  "files": {"gap": {"code": "ERR"}, "size": {"value": 5}, "read": {"value": [2, 3, 4]}},
  "authNative": {
    "features": ["auth-ui", "phone-auth", "secure-store", "session"],
    "unclaimed": {"code": "auth/missing-url-scheme"},
    "cancelled": {"code": "core/cancelled"},
    "replaced": {"first": {"code": "core/cancelled"}, "second": {"code": "core/cancelled"}},
    "persistence": {
      "set": {"value": "stored"},
      "get": {"value": "kept"},
      "removed": {"value": "removed"},
      "gone": {"value": null},
      "memoryOnly": false
    }
  }
}'
native=$(jq '.calls.messaging = ([range(100) | {key: "firebase.messaging.call\(.)", value: {value: {}}}] | from_entries)' <<< "$native")
stub=$(jq '.os = "linux" | .available = false | .configured = false | .capabilities.products = []
  | .calls.messaging[] = {code: "core/unavailable"}
  | (.beforeConfigure, .configureIncomplete, .configure, .configureAgain, .configureOther, .native, .fid,
    .permission, .crashed, .analytics, .secure[]) = {code: "core/unavailable"}
  | .authNative.persistence.memoryOnly = true' <<< "$native")
macos=$(jq '.os = "macos" | .capabilities.products = ["analytics", "crashlytics"] | .native.value.products = .capabilities.products
  | .capabilities.features = ["auth-ui", "secure-store", "session"]
  | .calls.messaging[] = {code: "core/unavailable"} | (.fid, .permission, .secure[]) = {code: "core/unavailable"}' <<< "$native")
ios=$(jq '.os = "ios" | .authNative.unclaimed = {code: "core/cancelled"}
  | .calls.auth["firebase.auth.verifyPhone"] = {code: "auth/missing-url-scheme"}' <<< "$native")
verify() {
  jq "$1" <<< "$native" > "$work/native.json"
  "$here/verify.sh" "$work/native.json" native
}
verify_ios() {
  jq "$1" <<< "$ios" > "$work/ios.json"
  "$here/verify.sh" "$work/ios.json" native
}
verify_macos() {
  jq "$1" <<< "$macos" > "$work/macos.json"
  "$here/verify.sh" "$work/macos.json" macos
}
verify_stub() {
  jq "$1" <<< "$stub" > "$work/stub.json"
  "$here/verify.sh" "$work/stub.json" stub
}
expect pass "a complete native result" verify .
expect pass "a complete iOS result" verify_ios .
expect pass "a complete stub result" verify_stub .
expect pass "a complete macOS result" verify_macos .
expect fail "a macOS app that lists a product with no macOS SDK" verify_macos '.capabilities.products += ["perf"] | .native.value.products += ["perf"]'
expect fail "a macOS app that lists installations without an id" verify_macos '.capabilities.products += ["installations"] | .native.value.products += ["installations"]'
expect fail "a macOS app without the Apple sheets" verify_macos '.capabilities.features = ["secure-store", "session"]'
expect fail "a macOS app without Crashlytics" verify_macos '.capabilities.products = ["analytics"] | .native.value.products = ["analytics"]'
expect fail "a result without the auth probe" verify 'del(.authNative)'
expect fail "an auth session that hangs" verify '.authNative.cancelled = {code: "probe/hung"}'
expect pass "a macOS session that a headless runner cannot open" verify_macos \
  '.authNative.cancelled = {code: "core/host-error"} | .authNative.replaced = {first: {code: "core/host-error"}, second: {code: "core/host-error"}}'
expect fail "an Android session that cannot open" verify '.authNative.cancelled = {code: "core/host-error"}'
expect fail "an iOS session that cannot open after another" verify_ios '.authNative.replaced.second = {code: "core/host-error"}'
expect fail "an auth call that answers no code" verify '.authNative.replaced.second = {code: "TypeError: x"}'
expect fail "a scheme the app does not claim that opens" verify '.authNative.unclaimed = {value: {}}'
expect fail "a keyring that loses the session" verify '.authNative.persistence.get = {value: null}'
expect fail "a keyring on a machine that has none for auth" verify_stub '.authNative.persistence.memoryOnly = false'
expect fail "a stub that answers a call" verify_stub '.calls.messaging[] = {value: {}}'
expect pass "a stub that copies a content uri with the platform resolver" verify_stub '.calls.storage["firebase.storage.copyUri"] = {code: "storage/file-not-found"}'
expect fail "a stub whose content uri copy answers no code" verify_stub '.calls.storage["firebase.storage.copyUri"] = {code: "TypeError: x"}'
expect fail "a stub that answers another storage call" verify_stub '.calls.storage["firebase.storage.getMetadata"] = {value: {}}'
expect fail "a keyring on a machine that has none" verify_stub '.secure.get = {value: {value: "kept"}}'
expect fail "a secure store that hangs" verify_stub '.secure.get = {code: "core/timeout"}'
expect fail "a secure store that loses a value" verify '.secure.get = {value: {value: null}}'
expect fail "a secure store that keeps a deleted value" verify '.secure.gone = {value: {value: "kept"}}'
expect fail "a stream that fails" verify '.stream.socket = "core/network"'
expect fail "a file that comes back wrong" verify '.files.read = {value: [1]}'
expect fail "a session for a scheme of the system" verify '.calls.auth["firebase.auth.openSession"] = {value: {}}'
expect fail "a call that answers no code" verify '.calls.messaging["firebase.messaging.call1"] = {code: "TypeError: x"}'
expect fail "an Analytics call that is unavailable" verify '.analytics = {code: "core/unavailable"}'
expect fail "an Analytics call that times out" verify '.analytics = {code: "core/timeout"}'
expect fail "an Analytics answer without an id" verify '.analytics = {value: {}}'
expect fail "an Analytics answer with an empty id" verify '.analytics = {value: {id: ""}}'
expect fail "a call without its SDK that times out" verify '.calls.perf["firebase.perf.startTrace"] = {code: "core/timeout"}'
expect fail "capabilities without a protocol" verify 'del(.capabilities.protocol)'
expect fail "a configure for another project that succeeds" verify '.configureOther = {value: {configured: true}}'

source "$here/lib.sh"
{ echo 'NSHFB-RESULT {}'; seq 1000000; } > "$work/long.log"
expect pass "a result followed by a long log" has_result "$work/long.log"
expect pass "a result beside a log that does not exist" has_result "$work/none.log" "$work/long.log"
expect fail "a log without a result" has_result "$work/none.log" "$work/native.json"

{
  echo '01-01 I/nsh: NSHFB-PART {"calls":{"perf":{"a":1}},"os":"web"}'
  echo '01-01 I/nsh: NSHFB-PART {"calls":{"core":{"b":2}}}'
  echo '01-01 I/nsh: NSHFB-PART {"calls":{"core":{"b":2}'
  echo '01-01 I/nsh: NSHFB-RESULT {"os":"web"}'
} > "$work/parts.log"
joins_parts() { [ "$(print_result "$work/parts.log" | jq -cS .)" = '{"calls":{"core":{"b":2},"perf":{"a":1}},"os":"web"}' ]; }
expect pass "a result in parts" joins_parts
expect pass "a result printed beside a log that does not exist" print_result "$work/none.log" "$work/parts.log"
echo 'panicked at src/lib.rs' > "$work/fatal.log"
expect fail "a failure line beside a log that does not exist" no_fatal_lines "$work/none.log" "$work/fatal.log"
expect pass "no failure line beside a log that does not exist" no_fatal_lines "$work/none.log" "$work/parts.log"

page() {
  local name=$1
  mkdir -p "$work/$name"
  echo "<title>$name</title><script>console.log('NSHFB-RESULT {\"page\":1}');$2</script>" > "$work/$name/index.html"
}
web() { ALIVE=10 "$here/web.sh" "$work/$1" "$work/$1.log" "$work/$1.json"; }
crashing_web() {
  (
    wait_for_result true "$work/crash.log" || exit
    sleep 2
    node "$here/devtools.mjs" 9333 Page.crash || true
  ) &
  web crash
}
page idle ""
page hang "setTimeout(() => { for (;;); }, 3000);"
page crash ""
expect pass "a page that stays alive" web idle
expect fail "a page that hangs" web hang
expect fail "a page that crashes" crashing_web

exit "$failed"
