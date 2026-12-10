#!/usr/bin/env bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
aar="$ROOT/crates/nsh-firebase-native/android/nsh-firebase-bridge.aar"
gradle -p "$ROOT/native/android" :bridge:assembleRelease
mkdir -p "$(dirname "$aar")"
cp "$ROOT/native/android/bridge/build/outputs/aar/bridge-release.aar" "$aar"
"$ROOT/scripts/native/aar-sources.sh" > "$aar.sources"
ls -l "$aar"
