#!/usr/bin/env bash
set -euo pipefail
shopt -s nullglob
cd "$(dirname "${BASH_SOURCE[0]}")/../examples/tsx-app"

nsh check
out="$(nsh build 2>&1)"
printf '%s\n' "$out"
if printf '%s' "$out" | grep -i warn | grep -qv 'without a doc comment'; then
  echo "test-packages: nsh build warned; fix the warning" >&2
  exit 1
fi

failed=()
for file in tests/*.test.tsx tests/contract/*.test.tsx; do
  echo "== $file"
  nsh test "$file" || failed+=("$file")
done
for app in tests/*/nsh.json; do
  dir="$(dirname "$app")"
  for file in "$dir"/*.test.tsx; do
    case "$file" in *.sandbox.test.tsx) continue ;; esac
    echo "== $file"
    (cd "$dir" && nsh test "$(basename "$file")") || failed+=("$file")
  done
done
if [ -f ../../web/host.test.tsx ]; then
  echo "== web/host.test.tsx"
  (cd ../../web && nsh test host.test.tsx) || failed+=("web/host.test.tsx")
fi
if [ ${#failed[@]} -gt 0 ]; then
  printf 'FAILED %s\n' "${failed[@]}" >&2
  exit 1
fi
