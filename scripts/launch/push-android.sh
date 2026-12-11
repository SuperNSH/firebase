#!/usr/bin/env bash
set -euo pipefail
apk=${1:?usage: push-android.sh <apk> <app id> <log> <result.json>}
id=${2:?}
log=${3:?}
result=${4:?}
here=$(dirname "$0")
source "$here/lib.sh"
source "$here/push-lib.sh"
service="$id/dev.nsh.firebase.messaging.NshFirebaseMessagingService"

adb root > /dev/null
adb wait-for-device
adb uninstall "$id" > /dev/null 2>&1 || true
adb install "$apk"
adb logcat -c
adb logcat -v time > "$log" 2>&1 &
logcat=$!
trap 'kill "$logcat" 2> /dev/null || true; grep -E "NSHFB-PUSH|AndroidRuntime" "$log" | tail -100' EXIT
alive() { adb shell pidof "$id" > /dev/null; }
launch() { adb shell monkey -p "$id" -c android.intent.category.LAUNCHER 1 > /dev/null; }

# why: the service is not exported; only root may start it, which keeps this path out of release builds.
deliver() {
  adb shell am startservice -n "$service" -a com.google.android.c2dm.intent.RECEIVE \
    --es google.message_id "$1" --es message_type gcm --es from 123456789012 --es probe 1 > /dev/null
}

launch
sleep 5
wait_for_result alive "$log"
print_result "$log" > "$result"
"$here/push-verify.sh" "$result"

failed=0
deliver probe-front
wait_for_push firebase.messaging.message probe-front "$log" || failed=1

activity=$(adb shell cmd package resolve-activity --brief "$id" | tail -1 | tr -d '\r')
adb shell am start -n "$activity" -f 0x20000000 --es google.message_id probe-press --es probe 1 > /dev/null
wait_for_push firebase.messaging.press probe-press "$log" || failed=1

adb shell am force-stop "$id"
# why: a stopped app may not start a service from the background unless it is on the temporary allowlist.
adb shell cmd deviceidle tempwhitelist -d 60000 "$id" > /dev/null
deliver probe-kept
sleep 3
adb shell am force-stop "$id"
launch
wait_for_push firebase.messaging.backgroundMessage probe-kept "$log" || failed=1

alive || { echo "the app did not survive its pushes" >&2; failed=1; }
no_fatal_lines "$log" || failed=1
if grep -A2 'FATAL EXCEPTION' "$log" | grep "$id"; then failed=1; fi
exit "$failed"
