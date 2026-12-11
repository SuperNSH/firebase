#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.."

messages=$(cargo clippy --workspace --lib --target wasm32-unknown-unknown --message-format json -- -W clippy::disallowed_methods)
found=$(jq -r 'select(.reason == "compiler-message" and .message.code.code == "clippy::disallowed_methods") | .message.spans[] | select(.is_primary) | "\(.file_name) \(.line_start):\(.column_start)"' <<< "$messages" | sort -u | cut -d' ' -f1 | uniq -c | awk '{ print $2, $1 }')
if ! diff scripts/clippy-portable-baseline.txt <(printf '%s' "${found:+$found$'\n'}"); then
  echo "the calls that panic on wasm (clippy.toml), counted per file, differ from scripts/clippy-portable-baseline.txt: < is the baseline, > is the code" >&2
  exit 1
fi
