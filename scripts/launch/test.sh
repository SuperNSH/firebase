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
  "available": true,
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
  "appCheck": {"code": "core/unavailable"},
  "analytics": {"value": {"id": "0123456789abcdef"}}
}'
verify() {
  jq "$1" <<< "$native" > "$work/native.json"
  "$here/verify.sh" "$work/native.json" native
}
expect pass "a complete native result" verify .
expect fail "an Analytics call that is unavailable" verify '.analytics = {code: "core/unavailable"}'
expect fail "an Analytics call that times out" verify '.analytics = {code: "core/timeout"}'
expect fail "an Analytics answer without an id" verify '.analytics = {value: {}}'
expect fail "an Analytics answer with an empty id" verify '.analytics = {value: {id: ""}}'
expect fail "an App Check call that times out" verify '.appCheck = {code: "core/timeout"}'
expect fail "capabilities without a protocol" verify 'del(.capabilities.protocol)'
expect fail "a configure for another project that succeeds" verify '.configureOther = {value: {configured: true}}'

source "$here/lib.sh"
{ echo 'NSHFB-RESULT {}'; seq 1000000; } > "$work/long.log"
expect pass "a result followed by a long log" has_result "$work/long.log"
expect pass "a result beside a log that does not exist" has_result "$work/none.log" "$work/long.log"
expect fail "a log without a result" has_result "$work/none.log" "$work/native.json"

page() {
  local name=$1
  mkdir -p "$work/$name"
  echo "<title>$name</title><script>console.log('NSHFB-RESULT {\"page\":1}');$2</script>" > "$work/$name/index.html"
}
web() { ALIVE=10 "$here/web.sh" "$work/$1" "$work/$1.log" "$work/$1.json"; }
crashing_web() {
  (
    until has_result "$work/crash.log"; do sleep 1; done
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
