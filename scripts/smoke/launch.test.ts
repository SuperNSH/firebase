import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { tsx } from "../../examples/tsx-app/tests/smoke/expected";
import { outcomeOf } from "../../examples/tsx-app/tests/smoke/outcome";

const TEST_LIMIT_MS = 60_000;

function launch(...script: string[]) {
  const out = mkdtempSync(join(tmpdir(), "launch-"));
  mkdirSync(join(out, "Smoke"));
  writeFileSync(join(out, "Smoke", "Smoke"), ["#!/bin/sh", ...script, ""].join("\n"), { mode: 0o755 });
  const { exitCode, stdout } = Bun.spawnSync(
    ["bun", join(import.meta.dir, "launch.ts"), "linux", out, "dev.nsh.firebase.smoke", "tsx"],
    { env: { ...process.env, SMOKE_RESULTS_WITHIN_MS: "5000" } },
  );
  return { exitCode, output: stdout.toString() };
}

const result = (fields: unknown) => `echo 'NSHFB-RESULT ${JSON.stringify(fields)}'`;
const results = Object.entries(tsx).map(([name, [outcome]]) => result({ name, outcome }));
const done = result({ done: results.length });
const stay = "exec sleep 60";

test("an app that stays alive with every expected result passes", () => {
  expect(launch(...results, done, stay).exitCode).toBe(0);
}, TEST_LIMIT_MS);

test("an app that exits after its results fails", () => {
  const { exitCode, output } = launch(...results, done, "sleep 3", "exit 0");
  expect(exitCode).toBe(1);
  expect(output).toContain("the app is gone: exit code 0");
}, TEST_LIMIT_MS);

test("an app that logs a panic fails even if it stays alive", () => {
  const { exitCode, output } = launch(...results, done, "echo thread main panicked at lib.rs", stay);
  expect(exitCode).toBe(1);
  expect(output).toContain("the app crashed: thread main panicked at lib.rs");
}, TEST_LIMIT_MS);

test("an app that never finishes its results fails", () => {
  const { exitCode, output } = launch(...results, stay);
  expect(exitCode).toBe(1);
  expect(output).toContain("no finished NSHFB-RESULT within 5 s");
}, TEST_LIMIT_MS);

test("a probe that never ends counts as hung", async () => {
  expect(await outcomeOf(() => new Promise(() => {}))).toBe("hung");
}, TEST_LIMIT_MS);

test("an app with a hung product fails", () => {
  const { exitCode, output } = launch(...results, result({ name: "auth", outcome: "hung" }), done, stay);
  expect(exitCode).toBe(1);
  expect(output).toContain("auth: hung, expected answered");
}, TEST_LIMIT_MS);
