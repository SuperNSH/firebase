RESULT_WAIT=90
ALIVE=${ALIVE:-20}
FATAL='panicked at|uncaught exception|did not start'

has_result() { cat "$@" 2> /dev/null | grep -q 'NSHFB-RESULT {'; }

wait_for_result() {
  local alive=$1 i
  shift
  for ((i = 0; i < RESULT_WAIT; i++)); do
    has_result "$@" && return 0
    "$alive" || { echo "the app exited before it printed a result" >&2; return 1; }
    sleep 1
  done
  echo "no NSHFB-RESULT line after $RESULT_WAIT s" >&2
  return 1
}

stays_alive() {
  sleep "$ALIVE"
  "$1" || { echo "the app did not stay alive for $ALIVE s" >&2; return 1; }
}

no_fatal_lines() {
  if cat "$@" 2> /dev/null | grep -E "$FATAL"; then
    echo "the app logged a failure" >&2
    return 1
  fi
}

print_result() {
  cat "$@" 2> /dev/null | sed -n 's/.*NSHFB-RESULT \({.*}\).*/\1/p' | tail -1
}
