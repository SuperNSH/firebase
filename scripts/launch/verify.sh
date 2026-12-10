#!/usr/bin/env bash
set -euo pipefail
file=${1:?usage: verify.sh <result.json> native|stub}
kind=${2:?usage: verify.sh <result.json> native|stub}
jq . "$file"
check() {
  jq -e "$2" "$file" > /dev/null || { echo "FAILED: $1" >&2; failed=1; }
}
failed=0
case $kind in
  native)
    check "a Firebase SDK is available" '.available == true'
    check "every product is linked" '.capabilities.products | sort == ["analytics", "crashlytics", "installations", "messaging"]'
    check "the SDK side reports the same products" '(.native.value.products | sort) == (.capabilities.products | sort)'
    check "a call before configure says so" '.beforeConfigure.code == "core/not-configured"'
    check "configure succeeds" '.configure.value.configured == true'
    check "the installation id has 22 characters" '.fid.value.id | length == 22'
    check "nobody was asked about notifications" '.permission.value.permission == "default"'
    check "the app did not crash before" '.crashed.value.crashed == false'
    check "analytics answered" '.analytics.value != null or .analytics.code != null'
    ;;
  stub)
    check "no Firebase SDK is available" '.available == false'
    check "no product is listed" '.capabilities.products == []'
    for call in beforeConfigure configure native fid permission crashed analytics; do
      check "$call is unavailable" ".$call.code == \"core/unavailable\""
    done
    ;;
  *) echo "unknown kind $kind" >&2; exit 2 ;;
esac
exit "$failed"
