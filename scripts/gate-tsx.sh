#!/usr/bin/env bash
set -euo pipefail
if [ $# -ne 2 ]; then
  echo "usage: gate-tsx.sh <entry> <testfile>" >&2
  exit 2
fi
ENTRY="$1"
TESTFILE="$2"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PKG="$ROOT/examples/tsx-app"
cd "$PKG"
for file in "$ENTRY" "$TESTFILE"; do
  if [ ! -f "$file" ]; then
    echo "gate-tsx: missing $file" >&2
    exit 2
  fi
done
nsh check
out="$(nsh build 2>&1)"
printf '%s\n' "$out"
if printf '%s' "$out" | grep -i warn | grep -qv 'without a doc comment'; then
  echo "gate-tsx: nsh build warned (entry $ENTRY); fix the warning" >&2
  exit 1
fi
nsh test "$TESTFILE"
