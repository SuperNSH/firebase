#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../native/ios/NshFirebase"
sdk=$(sed -n 's/.*firebase-ios-sdk\.git", exact: "\([0-9.]*\)".*/\1/p' Package.swift)
sources=$(find Package.swift Package.resolved Sources ../../../scripts/native/build-apple.sh -type f -not -path 'Sources/NshFirebase/*' | LC_ALL=C sort)
echo "$sdk-$(echo "$sources" | while read -r f; do shasum -a 256 "$f"; done | shasum -a 256 | cut -c1-12)"
