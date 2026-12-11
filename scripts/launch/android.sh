#!/usr/bin/env bash
set -euo pipefail
apk=${1:?usage: android.sh <apk> <app id> <log> <result.json>}
id=${2:?}
log=${3:?}
result=${4:?}
source "$(dirname "$0")/lib.sh"

adb uninstall "$id" > /dev/null 2>&1 || true
adb install "$apk"
adb logcat -c
adb logcat -v time > "$log" 2>&1 &
logcat=$!
trap 'kill "$logcat" 2> /dev/null || true; grep -iE "nsh|firebase|crashlytics|FA |FA-|AndroidRuntime|DEBUG|libc " "$log" | tail -300' EXIT
adb shell monkey -p "$id" -c android.intent.category.LAUNCHER 1
sleep 5
alive() { adb shell pidof "$id" > /dev/null; }

wait_for_result alive "$log"
stays_alive alive
no_fatal_lines "$log"
if grep -A2 'FATAL EXCEPTION' "$log" | grep "$id"; then exit 1; fi
if grep 'Fatal signal' "$log" | grep "$(adb shell pidof "$id")"; then exit 1; fi
print_result "$log" > "$result"
