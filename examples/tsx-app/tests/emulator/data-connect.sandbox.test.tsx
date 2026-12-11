import { expect, open, test } from "nsh/test";
import type { App } from "nsh/test";

test("queries, mutations, errors and live queries over the live emulator", async () => {
  const app: App = await open("../data-connect-app.tsx", { network: "live" });
  await app.waitUntil(() => !app.texts().includes("running"), { timeout: 60000 });
  expect(app.texts()[0]).toBe(
    JSON.stringify({
      listed: [["RUN-1", 4.5, { any: [1] }, "2024-02-29T12:30:45.500000Z"]],
      refused: "data-connect/unauthorized",
      missing: "data-connect/other",
      twice: "data-connect/partial-error",
      live: [1, 2],
    }),
  );
});
