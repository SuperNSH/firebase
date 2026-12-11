import { expect, open, test } from "nsh/test";
import { CALL_VECTORS } from "./runner.vectors.gen";

test("Firebase AI needs no native call, and its codes are the contract's", async () => {
  const app = await open("./ai-app.tsx", { clock: {} });
  await app.waitUntil(() => !app.texts().includes("running"), { timeout: 60_000 });
  const { codes, called, wire, public: named } = JSON.parse(app.texts().join(""));
  expect(Object.keys(CALL_VECTORS).filter((name) => name.startsWith("firebase.ai."))).toEqual([]);
  expect(called).toEqual([]);
  expect(codes.slice(0, 3)).toEqual(Array(3).fill("core/access-denied"));
  expect(codes.length).toBe(4);
  expect(named).toEqual(wire);
});
