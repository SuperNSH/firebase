#!/usr/bin/env bash
set -euo pipefail
app=${1:?usage: push-ios.sh <app bundle> <app id> <log> <result.json>}
id=${2:?}
log=${3:?}
result=${4:?}
here=$(dirname "$0")
source "$here/lib.sh"
source "$here/push-lib.sh"

udid=$(xcrun simctl list devices available -j | jq -r '
  [.devices | to_entries[] | select(.key | contains("iOS")) | {runtime: .key, devices: [.value[] | select(.name | startswith("iPhone"))]} | select(.devices | length > 0)]
  | sort_by(.runtime | capture("iOS-(?<major>[0-9]+)-(?<minor>[0-9]+)") | [(.major | tonumber), (.minor | tonumber)]) | last | .devices[0].udid')
xcrun simctl boot "$udid" 2> /dev/null || true
xcrun simctl bootstatus "$udid" -b > /dev/null
xcrun simctl uninstall "$udid" "$id" || true
xcrun simctl install "$udid" "$app"
work=$(mktemp -d)
app_pid=$(xcrun simctl launch --stdout="$log" --stderr="$log.stderr" "$udid" "$id" | awk '{print $NF}')
trap 'xcrun simctl terminate "$udid" "$id" 2> /dev/null || true; grep -h "NSHFB-PUSH" "$log" "$log.stderr" 2> /dev/null; rm -rf "$work"' EXIT
alive() { kill -0 "$app_pid" 2> /dev/null; }

wait_for_result alive "$log" "$log.stderr"
print_result "$log" "$log.stderr" > "$result"
"$here/push-verify.sh" "$result"

failed=0
cat > "$work/front.apns" << EOF
{"Simulator Target Bundle": "$id", "gcm.message_id": "probe-front", "google.c.sender.id": "123456789012",
 "aps": {"alert": {"title": "Probe", "body": "Probe"}}}
EOF
xcrun simctl push "$udid" "$id" "$work/front.apns"
wait_for_push firebase.messaging.message probe-front "$log" "$log.stderr" || failed=1

xcrun simctl launch "$udid" com.apple.Preferences > /dev/null
sleep 2
cat > "$work/back.apns" << EOF
{"Simulator Target Bundle": "$id", "gcm.message_id": "probe-back", "aps": {"content-available": 1}}
EOF
xcrun simctl push "$udid" "$id" "$work/back.apns"
wait_for_push firebase.messaging.backgroundMessage probe-back "$log" "$log.stderr" || failed=1

alive || { echo "the app did not survive its pushes" >&2; failed=1; }
no_fatal_lines "$log" "$log.stderr" || failed=1
exit "$failed"
