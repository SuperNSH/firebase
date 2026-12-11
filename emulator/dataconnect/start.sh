#!/usr/bin/env bash
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$HERE"

is_up() {
  [ "$(curl -s -o /dev/null -w '%{http_code}' --max-time 10 -H 'Content-Type: application/json' \
    -d '{"name":"projects/demo-nsh/locations/us-west2/services/nsh/connectors/movies","operationName":"ListMovies","variables":{"run":"-"}}' \
    http://127.0.0.1:19399/v1/projects/demo-nsh/locations/us-west2/services/nsh/connectors/movies:executeQuery)" = 200 ]
}

if is_up; then exit 0; fi

nohup npx --yes firebase-tools@15.25.1 emulators:start --only dataconnect --project demo-nsh \
  < /dev/null > emulator.log 2>&1 &

for _ in $(seq 1 240); do
  if is_up; then exit 0; fi
  sleep 1
done
echo "the Data Connect emulator did not answer within 240s; the end of its log:" >&2
tail -60 emulator.log >&2
exit 1
