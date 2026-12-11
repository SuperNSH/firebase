import { describe, expect, open, test } from "nsh/test";

async function run(name: string): Promise<unknown> {
  const app = await open("./App.tsx", { network: "live" });
  await app.press(`id:${name}`);
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("result ")), { timeout: 30_000 });
  return JSON.parse(app.texts().find((text) => text.startsWith("result "))!.slice("result ".length));
}

describe("storage files sandbox", () => {
  test("a file goes up and comes down", async () => {
    expect(await run("round-trip")).toEqual(["success", 700_000, "success", 700_000, true]);
  }, 60_000);
});
