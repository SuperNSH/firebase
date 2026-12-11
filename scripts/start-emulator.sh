#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if bash scripts/probe-emulator.sh >/dev/null 2>&1; then
  echo "emulator suite already up"
  exit 0
fi

if [ ! -x node_modules/.bin/firebase ]; then
  echo "node_modules/.bin/firebase is missing; run bun install first" >&2
  exit 2
fi

mkdir -p emulator
if [ -z "${JAVA_HOME:-}" ]; then
  export JAVA_HOME="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
fi
nohup node_modules/.bin/firebase emulators:start \
  --project demo-nsh \
  --config emulator/firebase.json \
  > emulator/emulator.log 2>&1 &
echo $! > emulator/emulator.pid

for _ in $(seq 1 90); do
  if bash scripts/probe-emulator.sh >/dev/null 2>&1; then
    bash scripts/probe-emulator.sh
    exit 0
  fi
  sleep 1
done

echo "emulator suite did not answer within 90s; the end of emulator/emulator.log:" >&2
tail -40 emulator/emulator.log >&2
exit 1
