PUSH_WAIT=${PUSH_WAIT:-30}

push_heard() {
  local event=$1 id=$2
  shift 2
  cat "$@" 2> /dev/null | grep -F 'NSHFB-PUSH' | grep -F "\"event\":\"$event\"" | grep -qF "\"messageId\":\"$id\""
}

wait_for_push() {
  local event=$1 id=$2 i
  shift 2
  for ((i = 0; i < PUSH_WAIT; i++)); do
    push_heard "$event" "$id" "$@" && { echo "ok: $event $id"; return 0; }
    sleep 1
  done
  echo "FAILED: no $event for $id after $PUSH_WAIT s" >&2
  return 1
}
