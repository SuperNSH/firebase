#!/usr/bin/env bash
set -euo pipefail
if [ $# -ne 1 ]; then
  echo "usage: gate-crate.sh <crate-name>" >&2
  exit 2
fi
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ -f "$ROOT/examples/$1/Cargo.toml" ]; then
  cd "$ROOT/examples/$1"
  cargo fmt --check
  cargo clippy --all-targets -- -D warnings -A clippy::disallowed_methods
  cargo test
else
  cd "$ROOT"
  cargo fmt -p "$1" -- --check
  cargo clippy -p "$1" --all-targets -- -D warnings -A clippy::disallowed_methods
  cargo test -p "$1"
fi
