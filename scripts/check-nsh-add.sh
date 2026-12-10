#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

jq -e '.nsh == ">=0.9.0"' nsh.json > /dev/null
jq -e '.nsh == ">=0.9.0" and .name == "nsh-firebase"' tsx/nsh.json > /dev/null
root_exports=$(jq -S '.exports | to_entries | map({key: .key, value: (.value | sub("^tsx/"; ""))}) | from_entries' nsh.json)
tsx_exports=$(jq -S '.exports' tsx/nsh.json)
[ "$root_exports" = "$tsx_exports" ] || { echo "nsh.json and tsx/nsh.json export different entry points" >&2; exit 1; }

app=$(mktemp -d)
trap 'rm -rf "$app"' EXIT
cd "$app"
echo '{ "name": "consumer", "id": "dev.supernsh.consumer", "entry": "App.tsx" }' > nsh.json
entries=()
while read -r entry; do entries+=("$entry"); done < <(jq -r '.exports | keys[]' "$ROOT/tsx/nsh.json")
{
  echo 'import { mount, Text } from "nsh";'
  echo 'import { demoOptions, initializeApp } from "nsh-firebase";'
  echo 'import { FirebaseStorage } from "nsh-firebase/storage";'
  for i in "${!entries[@]}"; do echo "import * as entry$i from \"${entries[$i]}\";"; done
  echo 'const app = initializeApp(demoOptions());'
  echo 'const label = [app.options.projectId, typeof FirebaseStorage,'
  for i in "${!entries[@]}"; do echo "  typeof entry$i,"; done
  echo '].join(":");'
  echo 'mount(() => <Text>{label}</Text>);'
} > App.tsx
nsh init .
nsh add --path "$ROOT/tsx"
nsh check
grep -q 'export \* from ".*/tsx/index"' .nsh/types/nsh-firebase.d.ts
while IFS=$'\t' read -r entry module; do
  [ "$entry" = nsh-firebase ] || grep -q "export \* from \".*/tsx/${module%.ts}\"" ".nsh/types/$entry.d.ts"
done < <(jq -r '.exports | to_entries[] | [.key, .value] | @tsv' "$ROOT/tsx/nsh.json")
nsh build
sed -i.bak 's/FirebaseStorage/FirebaseStoragee/g' App.tsx
if nsh check > check.log 2>&1; then echo "nsh check accepted a misspelled import" >&2; exit 1; fi
grep -q "FirebaseStoragee" check.log
