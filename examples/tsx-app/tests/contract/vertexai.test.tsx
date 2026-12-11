import { expect, open, test } from "nsh/test";
import { CALL_VECTORS } from "./runner.vectors.gen";

test("the Vertex AI alias needs no native call, and its codes are Firebase AI's", async () => {
  const app = await open("./vertexai-app.tsx", { clock: {} });
  await app.waitUntil(() => !app.texts().includes("running"));
  expect(JSON.parse(app.texts().join(""))).toEqual({
    code: "core/access-denied",
    location: "us-central1",
    sameCodes: true,
  });
  expect(Object.keys(CALL_VECTORS).filter((name) => name.startsWith("firebase.vertexai."))).toEqual([]);
});
