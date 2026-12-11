#!/usr/bin/env bash
set -euo pipefail
site=${1:?usage: web-host.sh <packaged web/ probe site> <log> <result.json>}
log=${2:?}
result=${3:?}
source "$(dirname "$0")/lib.sh"

printf '<!doctype html><title>close</title><script>close()</script>\n' > "$site/close.html"
python3 -m http.server 8124 --bind 127.0.0.1 --directory "$site" > /dev/null 2>&1 &
server=$!
profile=$(mktemp -d)
# why: the probe must start with Google's script hosts unreachable, as behind a blocker or a strict network.
google-chrome --headless=new --no-sandbox --disable-gpu --enable-unsafe-swiftshader --enable-logging=stderr \
  --disable-popup-blocking --host-resolver-rules='MAP www.gstatic.com ~NOTFOUND, MAP www.google.com ~NOTFOUND' \
  --user-data-dir="$profile" --remote-debugging-port=9334 --remote-allow-origins='*' http://127.0.0.1:8124/ > "$log" 2>&1 &
chrome=$!
trap 'kill "$chrome" "$server" 2> /dev/null || true; wait; cat "$log"' EXIT
alive() { kill -0 "$chrome" 2> /dev/null; }

wait_for_result alive "$log"
stays_alive alive
no_fatal_lines "$log"
if grep -E 'CONSOLE.*(RuntimeError|Uncaught|unreachable)' "$log"; then exit 1; fi
print_result "$log" > "$result"
jq -e '
  .webHost as $h
  | ($h.capabilities | ltrimstr("ok ") | fromjson) as $c
  | $c.platform == "web" and $c.protocol == 2
  and ($c.products | index("analytics") and index("perf"))
  and ($c.features | index("session") and index("recaptcha"))
  and $h.unknown == "core/host-error at once"
  and $h.configure == "ok {\"configured\":true}"
  and $h.analytics == "core/unavailable"
  and ($h.popup | startswith("ok ") and contains("code=probe"))
  and $h.closed == "core/cancelled"
' "$result" > /dev/null || { echo "the page host gave unexpected outcomes:" >&2; cat "$result" >&2; exit 1; }
