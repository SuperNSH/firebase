#!/usr/bin/env bash
set -euo pipefail
app=${1:?usage: ios-simulator.sh <app bundle> <app id> <log> <result.json>}
id=${2:?}
log=${3:?}
result=${4:?}
source "$(dirname "$0")/lib.sh"

udid=$(xcrun simctl list devices available -j | jq -r '
  [.devices | to_entries[] | select(.key | contains("iOS")) | {runtime: .key, devices: [.value[] | select(.name | startswith("iPhone"))]} | select(.devices | length > 0)]
  | sort_by(.runtime | capture("iOS-(?<major>[0-9]+)-(?<minor>[0-9]+)") | [(.major | tonumber), (.minor | tonumber)]) | last | .devices[0].udid')
xcrun simctl boot "$udid" 2> /dev/null || true
xcrun simctl bootstatus "$udid" -b > /dev/null
xcrun simctl uninstall "$udid" "$id" || true
xcrun simctl install "$udid" "$app"
xcrun simctl spawn "$udid" log stream --style compact --level debug \
  --predicate "subsystem == \"$id\" OR subsystem BEGINSWITH \"com.google\" OR (process == \"$(basename "$app" .app)\" AND messageType >= error)" \
  > "$log.unified" 2>&1 &
stream=$!
sleep 3
app_pid=$(xcrun simctl launch --stdout="$log" --stderr="$log.stderr" "$udid" "$id" | awk '{print $NF}')
trap 'kill "$stream" 2> /dev/null || true; xcrun simctl terminate "$udid" "$id" 2> /dev/null || true; for f in "$log" "$log.stderr" "$log.unified"; do echo "== $f"; tail -200 "$f"; done; find "$HOME/Library/Logs/DiagnosticReports" -name "$(basename "$app" .app)*" -exec head -c 12000 {} \;' EXIT
alive() { kill -0 "$app_pid" 2> /dev/null; }

wait_for_result alive "$log" "$log.stderr" "$log.unified"
stays_alive alive
no_fatal_lines "$log" "$log.stderr" "$log.unified"
print_result "$log" "$log.stderr" "$log.unified" > "$result"
