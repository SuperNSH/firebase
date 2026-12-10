#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

for target in x86_64-unknown-linux-gnu x86_64-pc-windows-msvc; do
  tree=$(cargo tree --workspace --exclude nsh-firebase-cli --target "$target" -e normal,build --prefix none --format '{p}' | sort -u)
  if found=$(grep -E '^(objc2[a-z0-9-]*|jni|nsh-native-deps|serde_json) ' <<< "$tree"); then
    echo "$target builds pull in a mobile dependency:" >&2
    echo "$found" >&2
    exit 1
  fi
  echo "$target: $(wc -l <<< "$tree") crates, none of them mobile-only"
done
