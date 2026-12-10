#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

messages=$(cargo clippy --workspace --lib --message-format json -- -W clippy::disallowed_methods)
found=$(jq -r 'select(.reason == "compiler-message" and .message.code.code == "clippy::disallowed_methods") | .message.spans[] | select(.is_primary) | .file_name' <<< "$messages" | sort -u)
new=$(comm -23 <(echo "$found") <(sort scripts/clippy-portable-baseline.txt))
if [ -n "$new" ]; then
  echo "these files call a method clippy.toml disallows because it panics on wasm:" >&2
  echo "$new" >&2
  exit 1
fi
