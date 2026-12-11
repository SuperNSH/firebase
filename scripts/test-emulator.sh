#!/usr/bin/env bash
set -euo pipefail
shopt -s nullglob
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [ -f emulator/functions/package.json ] && [ ! -d emulator/functions/node_modules ]; then
  (cd emulator/functions && (bun install || npm install --no-audit --no-fund))
fi

bash scripts/probe-emulator.sh || bash scripts/start-emulator.sh

collector_up() {
  curl -fsS -o /dev/null --max-time 2 http://127.0.0.1:18742/health
}

functions_up() {
  local code
  code=$(curl -s -o /tmp/functions-ping.json -w '%{http_code}' --max-time 30 \
    -H 'Content-Type: application/json' -X POST \
    -d '{"data":{}}' http://127.0.0.1:15001/demo-nsh/us-central1/ping || true)
  [ "$code" = "200" ] && grep -q '"pong":true' /tmp/functions-ping.json
}

collector=down
if collector_up; then collector=up; fi

runnable() {
  case $1 in
    analytics | monitor) [ "$collector" = up ] || { echo "SKIPPED the $1 sandbox tests (tools/collector is not running on 127.0.0.1:18742)"; return 1; } ;;
    functions) functions_up || { tail -40 "$ROOT/emulator/emulator.log" >&2 || true; echo "SKIPPED the functions sandbox tests (the functions runtime did not serve ping in 30s)"; return 1; } ;;
  esac
}

for file in crates/*/tests/emulator_*.rs; do
  test=$(basename "$file" .rs)
  crate=$(basename "$(dirname "$(dirname "$file")")")
  if runnable "${test#emulator_}"; then cargo test -p "$crate" --test "$test" -- --ignored; fi
done

cd examples/tsx-app
for file in tests/emulator/*.sandbox.test.tsx; do
  if runnable "$(basename "$file" .sandbox.test.tsx)"; then nsh test "$file"; fi
done
for file in tests/*/*.sandbox.test.tsx; do
  dir="$(dirname "$file")"
  [ "$dir" = "tests/emulator" ] && continue
  if runnable "$(basename "$dir")"; then (cd "$dir" && nsh test "$(basename "$file")"); fi
done
