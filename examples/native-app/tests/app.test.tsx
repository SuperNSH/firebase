import { expect, open, test } from "nsh/test";

test("without a Firebase SDK every native call is unavailable", async () => {
  const app = await open("../App.tsx");
  await app.waitFor('text:/"available":false/');
  const shown = app.texts().find((text: string) => text.startsWith("{"));
  const result = JSON.parse(shown ?? "{}");
  expect(result.capabilities.protocol).toBe(2);
  expect(result.capabilities.products).toEqual([]);
  expect(result.capabilities.features).toEqual(["session", "secure-store"]);
  expect(result.configured).toBe(false);
  expect(result.permission).toEqual({ code: "core/unavailable" });
  expect(result.configure).toEqual({ code: "core/unavailable" });
});
