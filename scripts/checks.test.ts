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
  "contract/wire.json": "[]",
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

test("parity fails while a pending marker remains", () => {
  const status = "| `signIn` | done | |\n| `signOut` | excluded | no such service |\n";
  const { exitCode, output } = check("check-parity.ts", {
    ...parity,
    "docs/status/auth.md": status,
    "contract/pending/auth": "",
  });
  expect(exitCode).toBe(1);
  expect(output).toContain("pending contract/pending/auth");
});

test("parity waits for the contract", () => {
  const { "contract/wire.json": _, ...rest } = parity;
  const { exitCode, output } = check("check-parity.ts", rest);
  expect(exitCode).toBe(0);
  expect(output).toContain("pending auth.rnfirebase.txt");
});

test.each(["publish", "pages"])("the %s job runs only on master and after every product check", async (name) => {
  const workflow = await Bun.file(join(import.meta.dir, "../.github/workflows/ci.yml")).text();
  const { jobs } = Bun.YAML.parse(workflow) as { jobs: Record<string, { if?: string; needs?: string[] }> };
  expect(jobs[name]!.if).toBe("github.event_name == 'push' && github.ref == 'refs/heads/master'");
  expect(jobs[name]!.needs).toEqual(expect.arrayContaining(["fast", "launch"]));
});

test("the Linux checks that ci.yml calls run on every branch push", async () => {
  const workflow = async (name: string) =>
    Bun.YAML.parse(await Bun.file(join(import.meta.dir, "../.github/workflows", name)).text()) as {
      jobs: Record<string, { uses?: string; "runs-on"?: string }>;
    };
  const { jobs } = await workflow("fast.yml");
  expect(Object.keys(jobs)).toEqual(["format", "rust", "wasm", "typescript", "contract", "parity", "emulator"]);
  expect([...new Set(Object.values(jobs).map((job) => job["runs-on"]))]).toEqual(["ubuntu-latest"]);
  expect((await workflow("ci.yml")).jobs.fast!.uses).toBe("./.github/workflows/fast.yml");
});

const contract = {
  "contract/wire.json": "[]",
  "contract/generate.ts": "process.exit(0);",
  "crates/nsh-firebase-auth/Cargo.toml": "",
  "crates/nsh-firebase-auth/tests/wire.rs": "",
  "examples/tsx-app/tests/contract/auth.test.tsx": "",
  "nsh.json": JSON.stringify({ exports: { "nsh-firebase": "a", "nsh-firebase/core": "b", "nsh-firebase/auth": "c" } }),
};

test("the contract check passes when every product has its specs", () => {
  expect(check("check-contract.ts", contract).exitCode).toBe(0);
});

test("the contract check fails while a pending marker remains", () => {
  const { exitCode, output } = check("check-contract.ts", { ...contract, "contract/pending/auth": "" });
  expect(exitCode).toBe(1);
  expect(output).toContain("contract/pending/auth");
});

test("the contract check fails when the generated files drift", () => {
  expect(check("check-contract.ts", { ...contract, "contract/generate.ts": "process.exit(1);" }).exitCode).toBe(1);
});

test("the contract check fails when the generator is gone", () => {
  const { "contract/generate.ts": _, ...rest } = contract;
  expect(check("check-contract.ts", rest).exitCode).toBe(1);
});

test("the contract check fails when a finished product has no specs", () => {
  const { "crates/nsh-firebase-auth/tests/wire.rs": _, ...rest } = contract;
  const { exitCode, output } = check("check-contract.ts", rest);
  expect(exitCode).toBe(1);
  expect(output).toContain("crates/nsh-firebase-auth/tests/wire.rs");
});

test("no Android archive is committed", () => {
  const listed = Bun.spawnSync(["git", "ls-files", "*.aar"], { cwd: join(import.meta.dir, "..") });
  expect(listed.exitCode).toBe(0);
  expect(listed.stdout.toString()).toBe("");
});
