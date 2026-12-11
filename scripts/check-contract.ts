import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const WITHOUT_WIRE_CALLS = ["core", "monitor"];

const root = process.argv[2] ?? join(import.meta.dir, "..");
const at = (...path: string[]) => join(root, ...path);

if (!existsSync(at("contract/wire.json")) && !existsSync(at("contract/generate.ts"))) {
  console.log("::notice::contract/ has neither wire.json nor generate.ts, so there is no contract to check yet");
  process.exit(0);
}

const failures: string[] = [];
function run(...command: string[]): void {
  const { exitCode } = Bun.spawnSync(command, { cwd: at(), stdout: "inherit", stderr: "inherit" });
  if (exitCode !== 0) failures.push(`${command.join(" ")} exited with ${exitCode}`);
}

run("bun", "contract/generate.ts", "--check");

if (existsSync(at("contract/pending"))) {
  for (const marker of readdirSync(at("contract/pending")).sort()) {
    failures.push(`contract/pending/${marker} remains; every product must be finished`);
  }
}

const { exports } = JSON.parse(readFileSync(at("nsh.json"), "utf8")) as { exports: Record<string, string> };
for (const entry of Object.keys(exports)) {
  const product = entry.split("/")[1];
  if (product === undefined || WITHOUT_WIRE_CALLS.includes(product)) continue;
  const specs = [`examples/tsx-app/tests/contract/${product}.test.tsx`];
  if (existsSync(at("crates", `nsh-firebase-${product}`))) specs.push(`crates/nsh-firebase-${product}/tests/wire.rs`);
  const missing = specs.filter((spec) => !existsSync(at(spec)));
  if (missing.length > 0) failures.push(`${product} has no ${missing.join(" or ")}`);
  else console.log(`ok ${product}`);
}

for (const failure of failures) console.log(`::error::${failure}`);
process.exit(failures.length > 0 ? 1 : 0);
