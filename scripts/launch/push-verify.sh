#!/usr/bin/env bash
set -euo pipefail
file=${1:?usage: push-verify.sh <result.json>}
failed=0
check() {
  jq -e "$2" "$file" > /dev/null || { echo "FAILED: $1" >&2; failed=1; }
}
check "the push probe ran" '.push | type == "object" and length == 6'
check "every push call answers a value or a listed code" \
  '[.push[] | has("value") or (.code | test("^(core|messaging)/[a-z-]+$"))] | all'
check "no push call hangs" '[.push[] | select(.code == "probe/hung")] | length == 0'
check "a token is never printed" '.push.token | has("code") or .value.token == "present"'
check "an unknown background id is not an error" '.push.backgroundDone | has("value") or .code == "core/unavailable"'
exit "$failed"
