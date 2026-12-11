import { expect, open, test } from "nsh/test";

test("without a Firebase SDK every native call is unavailable", async () => {
  const app = await open("../App.tsx");
  await app.waitFor('text:/"available":false/');
  const shown = app.texts().find((text: string) => text.startsWith("{"));
  const result = JSON.parse(shown ?? "{}");
  expect(result.capabilities).toEqual({ protocol: 2, features: [], products: [] });
  expect(result.permission).toEqual({ code: "core/unavailable" });
  expect(result.configure).toEqual({ code: "core/unavailable" });
});
