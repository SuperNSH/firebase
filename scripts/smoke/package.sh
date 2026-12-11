#!/usr/bin/env bash
set -euo pipefail

log=$(mktemp)
nsh package "$@" 2>&1 | tee "$log"
if grep -q "did not build, so it has the prebuilt one" "$log"; then
  echo "::error::nsh package fell back to the prebuilt runner, so this is not the app's own build"
  exit 1
fi
