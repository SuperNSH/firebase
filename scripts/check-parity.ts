import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const ROW = /^\|\s*((?:`[^`]+`[,\s]*)+)\|\s*(done|excluded)\s*\|\s*([^|]*)/gm;

function decided(markdown: string): Set<string> {
  const names = new Set<string>();
  for (const [, cell, decision, note] of markdown.matchAll(ROW)) {
    if (decision === "excluded" && note!.trim() === "") continue;
    for (const [, name] of cell!.matchAll(/`([^`]+)`/g)) names.add(name!);
  }
  return names;
}

const root = process.argv[2] ?? join(import.meta.dir, "..");
const lists = join(root, "contract/parity");
const pending = join(root, "contract/pending");
const contract = existsSync(join(root, "contract/wire.json"));
let failed = false;

for (const marker of existsSync(pending) ? readdirSync(pending).sort() : []) {
  failed = true;
  console.log(`pending contract/pending/${marker}: every product must be finished, so no marker may remain`);
}

for (const list of readdirSync(lists).sort()) {
  const product = list.split(".")[0]!;
  if (!contract) {
    console.log(`pending ${list}`);
    continue;
  }
  const status = join(root, "docs/status", `${product}.md`);
  const names = existsSync(status) ? decided(readFileSync(status, "utf8")) : new Set<string>();
  const missing = readFileSync(join(lists, list), "utf8").split("\n").filter((name) => name !== "" && !names.has(name));
  if (missing.length === 0) {
    console.log(`ok ${list}`);
    continue;
  }
  failed = true;
  console.log(`missing ${list}: docs/status/${product}.md has no done or excluded row for ${missing.join(", ")}`);
}

process.exit(failed ? 1 : 0);
