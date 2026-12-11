#!/usr/bin/env bash
set -euo pipefail
executable=${1:?usage: desktop.sh <executable> <log> <result.json> [app.log]}
log=${2:?}
result=${3:?}
app_log=${4:-$log}
source "$(dirname "$0")/lib.sh"

launch=("$executable")
if [ "$(uname)" = Linux ]; then
  launch=(env DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent "$executable")
fi
"${launch[@]}" > "$log" 2>&1 &
pid=$!
trap 'kill "$pid" 2> /dev/null || true; cat "$log"; [ "$app_log" = "$log" ] || cat "$app_log" 2> /dev/null || true' EXIT
alive() { kill -0 "$pid" 2> /dev/null; }

wait_for_result alive "$log" "$app_log"
stays_alive alive
no_fatal_lines "$log" "$app_log"
print_result "$log" "$app_log" > "$result"
