#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

eval "$(grep -m1 '^CRATES=(' scripts/publish-crates.sh)"
metadata=$(cargo metadata --no-deps --format-version 1)

publishable=$(jq -r '.packages[] | select(.publish == null) | .name' <<< "$metadata" | sort)
listed=$(printf '%s\n' "${CRATES[@]}" | sort)
if ! diff <(echo "$listed") <(echo "$publishable"); then
  echo "publish-crates.sh CRATES (<) and the crates without publish = false (>) differ" >&2
  exit 1
fi

published=" "
for crate in "${CRATES[@]}"; do
  for dependency in $(jq -r --arg c "$crate" '.packages[] | select(.name == $c) | .dependencies[] | select(.kind == null and .path != null) | .name' <<< "$metadata"); do
    case $published in
      *" $dependency "*) ;;
      *) echo "publish-crates.sh CRATES lists $crate before its dependency $dependency" >&2; exit 1 ;;
    esac
  done
  published="$published$crate "
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git clone -q . "$work/firebase"
"$work/firebase/scripts/release.sh" bump 99.0.0
echo "${#CRATES[@]} crates publish, and release.sh can bump them"
