#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

jq -e '.nsh == ">=0.10.1"' nsh.json > /dev/null
jq -e '.nsh == ">=0.10.1" and .name == "nsh-firebase"' tsx/nsh.json > /dev/null
root_exports=$(jq -S '.exports | to_entries | map({key: .key, value: (.value | sub("^tsx/"; ""))}) | from_entries' nsh.json)
tsx_exports=$(jq -S '.exports' tsx/nsh.json)
[ "$root_exports" = "$tsx_exports" ] || { echo "nsh.json and tsx/nsh.json export different entry points" >&2; exit 1; }

app=$(mktemp -d)
trap 'rm -rf "$app"' EXIT
cd "$app"
echo '{ "name": "consumer", "id": "dev.supernsh.consumer", "entry": "App.tsx" }' > nsh.json
entries=()
while read -r entry; do entries+=("$entry"); done < <(jq -r '.exports | keys[]' "$ROOT/tsx/nsh.json")
cat > App.tsx <<'TSX'
import { mount, Text } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase";
import { FirebaseError } from "nsh-firebase/core";
import { Auth } from "nsh-firebase/auth";
import { Database } from "nsh-firebase/database";
import { FirebaseStorage } from "nsh-firebase/storage";
import { Messaging } from "nsh-firebase/messaging";
import { QueuedAnalytics } from "nsh-firebase/analytics";
import { createPerfmon } from "nsh-firebase/perf";
import { Monitor } from "nsh-firebase/monitor";
import { firestore } from "nsh-firebase/firestore";
import { RemoteConfig } from "nsh-firebase/remote-config";
import { getCrashlytics } from "nsh-firebase/crashlytics";
import { getInstallations } from "nsh-firebase/installations";
import { getAppCheck } from "nsh-firebase/app-check";
import { Functions } from "nsh-firebase/functions";

const app = initializeApp(demoOptions());
const label = [
  typeof FirebaseError,
  typeof Auth,
  typeof Database,
  typeof FirebaseStorage,
  typeof Messaging,
  typeof QueuedAnalytics,
  typeof createPerfmon,
  typeof Monitor,
  typeof firestore,
  typeof RemoteConfig,
  typeof getCrashlytics,
  typeof getInstallations,
  typeof getAppCheck,
  typeof Functions,
  app.options.projectId,
].join(":");

mount(() => <Text>{label}</Text>);
TSX
{
  for i in "${!entries[@]}"; do echo "import * as entry$i from \"${entries[$i]}\";"; done
  printf 'console.log('
  for i in "${!entries[@]}"; do printf 'typeof entry%s, ' "$i"; done
  echo ');'
} >> App.tsx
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
