#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
aar="$ROOT/crates/nsh-firebase-native/android/nsh-firebase-bridge.aar"
[ "$("$ROOT/scripts/native/aar-sources.sh")" = "$(cat "$aar.sources")" ] || {
  echo "nsh-firebase-bridge.aar is stale: run scripts/native/build-aar.sh" >&2
  exit 1
}
