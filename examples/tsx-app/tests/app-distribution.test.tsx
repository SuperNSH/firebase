import { expect, open, test } from "nsh/test";
import { CALL_VECTORS } from "./contract/runner.vectors.gen";

test("every reply comes back as the tester's state or a release", async () => {
  const app = await open("./app-distribution-app.tsx", { clock: {} });
  await app.waitUntil(() => !app.texts().includes("running"));
  const { replies } = JSON.parse(app.texts().join(""));
  const releases = CALL_VECTORS["firebase.appDistribution.checkForUpdate"].replies.map(({ release }) => release);
  expect(replies).toEqual([true, true, ...releases, null]);
});
