#!/usr/bin/env bash
set -euo pipefail
file=${1:?usage: auth-verify.sh <result.json>}
failed=0
check() {
  jq -e "$2" "$file" > /dev/null || { echo "FAILED: $1" >&2; failed=1; }
}
os=$(jq -r .os "$file")
phone='.calls.auth["firebase.auth.verifyPhone"]'
check "the auth probe ran" '.authNative | type == "object"'
check "no auth call hangs" '[.authNative | .. | objects | select(.code? == "probe/hung")] | length == 0'
check "every auth call answers a value or a listed code" \
  '[.authNative | .. | objects | select(has("code")) | .code | test("^(core|auth)/[a-z-]+$")] | all'
check "the app answered phone verification" "$phone | has(\"code\") or has(\"value\")"
check "no keyring never loses the session" \
  '.authNative.persistence | .get.value == "kept" and (.gone.value == null) and (.set | has("value"))'
case $os in
  ios)
    check "verifyPhone without its URL scheme says so" \
      "$phone.code | IN(\"auth/missing-url-scheme\", \"core/unavailable\")"
    ;;
  android)
    check "an invalid number is a code" "$phone.code | test(\"^(auth|core)/\")"
    ;;
esac
case $os in
  android | macos)
    check "a scheme the app does not claim is refused" '.authNative.unclaimed.code == "auth/missing-url-scheme"'
    ;;
esac
case $os in
  android)
    check "a closed session is core/cancelled" '.authNative.cancelled.code == "core/cancelled"'
    check "a new session cancels the one before" '.authNative.replaced.first.code == "core/cancelled"'
    check "the newer session is closed too" '.authNative.replaced.second.code == "core/cancelled"'
    ;;
  ios)
    check "a closed session is core/cancelled" '.authNative.cancelled.code == "core/cancelled"'
    check "a new session never leaves the one before waiting" \
      '.authNative.replaced.first.code | IN("core/cancelled", "core/host-error")'
    check "the newer session is closed too" \
      '.authNative.replaced.second.code | IN("core/cancelled", "core/host-error")'
    ;;
  linux | windows | macos)
    check "a closed session ends without a value" \
      '.authNative.cancelled.code | IN("core/cancelled", "core/host-error")'
    check "a new session never leaves the one before waiting" \
      '.authNative.replaced.first.code | IN("core/cancelled", "core/host-error")'
    ;;
  web)
    check "a page has no sign-in session" '.authNative.cancelled.code == "core/unavailable"'
    ;;
esac
case $os in
  linux | web)
    check "without a keyring the session stays in memory" '.authNative.persistence.memoryOnly == true'
    ;;
  android | windows)
    check "the keyring keeps the session" '.authNative.persistence.memoryOnly == false'
    ;;
esac
exit "$failed"
