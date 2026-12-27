#!/usr/bin/env bash
set -euo pipefail
file=${1:?usage: verify.sh <result.json> native|macos|stub}
kind=${2:?usage: verify.sh <result.json> native|macos|stub}
jq . "$file"
check() {
  jq -e "$2" "$file" > /dev/null || { echo "FAILED: $1" >&2; failed=1; }
}
failed=0
linked() {
  check "a Firebase SDK is available" '.available == true'
  check "a product whose SDK is missing is unavailable" '.capabilities.products as $linked
    | [.calls | to_entries[] | select(.key | IN("auth", "core", "storage") or IN($linked[]) | not) | .value[].code]
    | all(. == "core/unavailable")'
  check "every call answers a value or a code" '[.calls[][] | has("value") or (.code | test("^[a-z-]+/[a-z-]+$"))] | length > 90 and all'
  check "the app is configured" '.configured == true'
  check "the SDK side reports the same products" '(.native.value.products | sort) == (.capabilities.products | sort)'
  check "configure without an app id is refused" '.configureIncomplete.code == "core/invalid-argument"'
  check "configure succeeds without a sender id" '.configure.value.configured == true'
  check "configure succeeds again for the same app" '.configureAgain.value.configured == true'
  check "configure refuses another app" '.configureOther.code == "core/config-mismatch"'
  check "the app did not crash before" '.crashed.value.crashed == false'
  check "analytics has an app instance id" '.analytics.value.id | type == "string" and length > 0'
}
check "the module names its protocol" '.capabilities.protocol == 2'
case $kind in
  native)
    linked
    check "the first products are linked" '["analytics", "crashlytics", "installations", "messaging"] - .capabilities.products == []'
    check "a picked file is copied for the upload" '.extras.copyUri.copied.size == 3'
    check "a call before configure says so" '.beforeConfigure.code == "core/not-configured"'
    check "the installation id has 22 characters" '.fid.value.id | length == 22'
    check "nobody was asked about notifications" '.permission.value.permission == "default"'
    ;;
  macos)
    linked
    check "the products that need no keychain are linked" '["analytics", "crashlytics"] - .capabilities.products == []'
    check "only products with a macOS SDK are listed" \
      '.capabilities.products - ["analytics", "appCheck", "crashlytics", "installations", "messaging", "remote-config"] == []'
    check "the Apple sign-in sheets are listed" '.capabilities.features | index("auth-ui") != null'
    check "a linked installations product has a 22 character id" \
      '(.capabilities.products | index("installations")) == null or (.fid.value.id | length == 22)'
    check "a linked messaging product asked nobody about notifications" \
      '(.capabilities.products | index("messaging")) == null or .permission.value.permission == "default"'
    ;;
  stub)
    check "no Firebase SDK is available" '.available == false'
    check "no product is listed" '.capabilities.products == []'
    for call in beforeConfigure configureIncomplete configure configureAgain configureOther native fid permission crashed analytics; do
      check "$call is unavailable" ".$call.code == \"core/unavailable\""
    done
    check "a content uri copy answers without an SDK" \
      '.calls.storage["firebase.storage.copyUri"] // {code: "core/unavailable"} | .code | test("^(core|storage)/[a-z-]+$")'
    check "every other call is unavailable" \
      '[.calls | del(.auth, .storage["firebase.storage.copyUri"]) | .[][].code] | length > 90 and all(. == "core/unavailable")'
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
"$(dirname "$0")/auth-verify.sh" "$file" || failed=1
exit "$failed"
