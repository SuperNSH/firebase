#!/usr/bin/env bash
set -euo pipefail
app=${1:?usage: vendor-android.sh <app directory>}
root=$(cd "$(dirname "$0")/../.." && pwd)
cargo run --quiet --manifest-path "$root/Cargo.toml" -p nsh-firebase-cli -- setup --app "$app"
du -sh "$app/android/maven"
