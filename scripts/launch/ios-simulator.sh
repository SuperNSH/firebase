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
xcrun simctl install "$udid" "$app" >&2 || { echo "simctl install failed" >&2; exit 1; }
echo "simctl install: ok" >&2
xcrun simctl spawn "$udid" log stream --style compact --level debug \
  --predicate "subsystem == \"$id\" OR subsystem BEGINSWITH \"com.google\" OR (process == \"$(basename "$app" .app)\" AND messageType >= error)" \
  > "$log.unified" 2>&1 &
stream=$!
# why: bash runs this trap with the redirection of the command that failed, so it names stderr itself.
trap '{ kill "$stream" 2> /dev/null || true; xcrun simctl terminate "$udid" "$id" 2> /dev/null || true; for f in "$log" "$log.stderr" "$log.unified"; do if [ -e "$f" ]; then echo "== $f"; tail -200 "$f"; else echo "== $f was not created"; fi; done; find "$HOME/Library/Logs/DiagnosticReports" -name "$(basename "$app" .app)*" -exec head -c 12000 {} \;; } >&2' EXIT
sleep 3
launched=$(xcrun simctl launch --stdout="$log" --stderr="$log.stderr" "$udid" "$id") || { echo "simctl launch failed: $launched" >&2; exit 1; }
echo "simctl launch: $launched" >&2
app_pid=${launched##* }
alive() { kill -0 "$app_pid" 2> /dev/null; }

wait_for_result alive "$log" "$log.stderr" "$log.unified"
stays_alive alive
no_fatal_lines "$log" "$log.stderr" "$log.unified"
print_result "$log" "$log.stderr" "$log.unified" > "$result"
