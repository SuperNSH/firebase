import { expect, open, test } from "nsh/test";
import { CALL_VECTORS } from "./contract/runner.vectors.gen";

const NAME = "firebase.phoneNumberVerification.";

async function results(): Promise<Record<string, unknown>> {
  const app = await open("./phone-number-verification-app.tsx", { clock: {} });
  await app.waitUntil(() => !app.texts().includes("running"));
  return JSON.parse(app.texts().join("")) as Record<string, unknown>;
}

test("a verified number has its nonce and claims or null", async () => {
  const replies = CALL_VECTORS[`${NAME}verifiedNumber`].replies.map((reply) => ({ nonce: null, claims: null, ...reply }));
  expect((await results()).replies).toEqual(replies.flatMap((reply) => [reply, reply]));
});

test("support is asked for every SIM by default", async () => {
  expect((await results()).support).toEqual([
    CALL_VECTORS[`${NAME}supportInfo`].replies[0].results,
    [{ name: `${NAME}supportInfo`, args: {} }],
    "payload",
  ]);
});

test("empty arguments are refused before the native call", async () => {
  const invalid = "core/invalid-argument";
  expect((await results()).refused).toEqual([invalid, invalid, invalid, invalid, true, "pnv/carrier-not-supported"]);
});
