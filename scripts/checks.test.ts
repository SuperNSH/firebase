import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

function tree(files: Record<string, string>): string {
  const root = mkdtempSync(join(tmpdir(), "checks-"));
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  return root;
}

function check(script: string, files: Record<string, string>) {
  const { exitCode, stdout } = Bun.spawnSync(["bun", join(import.meta.dir, script), tree(files)]);
  return { exitCode, output: stdout.toString() };
}

const parity = {
  "contract/pending/other": "",
  "contract/parity/auth.rnfirebase.txt": "signIn\nsignOut\n",
};

test("parity passes when every reference name is done or excluded with a reason", () => {
  const status = "| `signIn` | done | |\n| `signOut` | excluded | no such service |\n";
  expect(check("check-parity.ts", { ...parity, "docs/status/auth.md": status }).exitCode).toBe(0);
});

test("parity fails on a name the status page leaves out", () => {
  const { exitCode, output } = check("check-parity.ts", { ...parity, "docs/status/auth.md": "| `signIn` | done | |\n" });
  expect(exitCode).toBe(1);
  expect(output).toContain("no done or excluded row for signOut");
});

test("parity fails on an exclusion without a reason", () => {
  const status = "| `signIn`, `signOut` | excluded | |\n";
  expect(check("check-parity.ts", { ...parity, "docs/status/auth.md": status }).exitCode).toBe(1);
});

test("parity reports a pending product without failing", () => {
  const { exitCode, output } = check("check-parity.ts", { ...parity, "contract/pending/auth": "" });
  expect(exitCode).toBe(0);
  expect(output).toContain("pending auth.rnfirebase.txt");
});

const contract = {
  "contract/wire.json": "[]",
  "contract/generate.ts": "process.exit(0);",
  "contract/pending/auth": "",
  "crates/nsh-firebase-auth/Cargo.toml": "",
  "nsh.json": JSON.stringify({ exports: { "nsh-firebase": "a", "nsh-firebase/core": "b", "nsh-firebase/auth": "c" } }),
};

test("the contract check passes while its products are pending", () => {
  expect(check("check-contract.ts", contract).exitCode).toBe(0);
});

test("the contract check fails when the generated files drift", () => {
  expect(check("check-contract.ts", { ...contract, "contract/generate.ts": "process.exit(1);" }).exitCode).toBe(1);
});

test("the contract check fails when the generator is gone", () => {
  const { "contract/generate.ts": _, ...rest } = contract;
  expect(check("check-contract.ts", rest).exitCode).toBe(1);
});

test("the contract check fails when a finished product has no specs", () => {
  const { "contract/pending/auth": _, ...rest } = contract;
  const { exitCode, output } = check("check-contract.ts", rest);
  expect(exitCode).toBe(1);
  expect(output).toContain("crates/nsh-firebase-auth/tests/wire.rs");
});
