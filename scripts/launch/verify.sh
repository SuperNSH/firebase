#!/usr/bin/env bash
set -euo pipefail
file=${1:?usage: verify.sh <result.json> native|stub}
kind=${2:?usage: verify.sh <result.json> native|stub}
jq . "$file"
check() {
  jq -e "$2" "$file" > /dev/null || { echo "FAILED: $1" >&2; failed=1; }
}
failed=0
check "the module names its protocol" '.capabilities.protocol == 2'
case $kind in
  native)
    check "a Firebase SDK is available" '.available == true'
    check "the first products are linked" '["analytics", "crashlytics", "installations", "messaging"] - .capabilities.products == []'
    check "a product whose SDK is missing is unavailable" '.capabilities.products as $linked
      | [.calls | to_entries[] | select(.key | IN("auth", "core", "storage") or IN($linked[]) | not) | .value[].code]
      | all(. == "core/unavailable")'
    check "every call answers a value or a code" '[.calls[][] | has("value") or (.code | test("^[a-z-]+/[a-z-]+$"))] | length > 90 and all'
    check "the app is configured" '.configured == true'
    check "the SDK side reports the same products" '(.native.value.products | sort) == (.capabilities.products | sort)'
    check "a call before configure says so" '.beforeConfigure.code == "core/not-configured"'
    check "configure without an app id is refused" '.configureIncomplete.code == "core/invalid-argument"'
    check "configure succeeds without a sender id" '.configure.value.configured == true'
    check "configure succeeds again for the same app" '.configureAgain.value.configured == true'
    check "configure refuses another app" '.configureOther.code == "core/config-mismatch"'
    check "the installation id has 22 characters" '.fid.value.id | length == 22'
    check "nobody was asked about notifications" '.permission.value.permission == "default"'
    check "the app did not crash before" '.crashed.value.crashed == false'
    check "analytics has an app instance id" '.analytics.value.id | type == "string" and length > 0'
    ;;
  stub)
    check "no Firebase SDK is available" '.available == false'
    check "no product is listed" '.capabilities.products == []'
    for call in beforeConfigure configureIncomplete configure configureAgain configureOther native fid permission crashed analytics; do
      check "$call is unavailable" ".$call.code == \"core/unavailable\""
    done
    check "every other call is unavailable" '[.calls | del(.auth) | .[][].code] | length > 90 and all(. == "core/unavailable")'
    ;;
  *) echo "unknown kind $kind" >&2; exit 2 ;;
esac
os=$(jq -r .os "$file")
if [ "$os" = web ]; then
  check "a page has no sign-in session" '.calls.auth["firebase.auth.openSession"].code == "core/unavailable"'
else
  check "a session for a scheme of the system is refused" '.calls.auth["firebase.auth.openSession"].code == "core/invalid-argument"'
  check "a request from Rust opens" '.stream.http == "opened 204"'
  check "a socket from Rust opens" '.stream.socket == "opened 101"'
  check "a file is written and read in chunks" '.files.read.value == [2, 3, 4] and .files.size.value == 5'
  check "a chunk after a gap is refused" '.files.gap | has("code")'
fi
case $os in
  android | windows)
    check "the secure store keeps a value" '.secure.get.value.value == "kept"'
    check "the secure store forgets a value" '.secure.gone.value | has("value") and .value == null'
    ;;
  linux | web)
    check "there is no secure store" '[.secure[].code] | length == 4 and all(. == "core/unavailable")'
    ;;
esac
exit "$failed"
