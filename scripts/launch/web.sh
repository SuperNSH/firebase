#!/usr/bin/env bash
set -euo pipefail
site=${1:?usage: web.sh <directory with index.html> <log> <result.json>}
log=${2:?}
result=${3:?}
source "$(dirname "$0")/lib.sh"

python3 -m http.server 8123 --bind 127.0.0.1 --directory "$site" > /dev/null 2>&1 &
server=$!
profile=$(mktemp -d)
chrome_bin=$(command -v google-chrome || echo '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome')
"$chrome_bin" --headless=new --no-sandbox --disable-gpu --enable-unsafe-swiftshader --enable-logging=stderr \
  --user-data-dir="$profile" --remote-debugging-port=9333 --remote-allow-origins='*' http://127.0.0.1:8123/ > "$log" 2>&1 &
chrome=$!
trap 'kill "$chrome" "$server" 2> /dev/null || true; wait; cat "$log"' EXIT
alive() { kill -0 "$chrome" 2> /dev/null; }
page_answers() { alive && node "$(dirname "$0")/devtools.mjs" 9333 Runtime.evaluate '{"expression":"1"}'; }

wait_for_result alive "$log"
stays_alive page_answers
no_fatal_lines "$log"
if grep -E 'CONSOLE.*(RuntimeError|Uncaught|unreachable)' "$log"; then exit 1; fi
print_result "$log" > "$result"
