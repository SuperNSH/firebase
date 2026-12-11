import { describe, expect, open, test } from "nsh/test";

const CASES = "../storage-cases-app.tsx";
const FILES = "../storage-files/App.tsx";

async function run(entry: string, name: string): Promise<unknown> {
  const app = await open(entry, { network: "live" });
  await app.press(`id:${name}`);
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("result ")), { timeout: 30_000 });
  return JSON.parse(app.texts().find((text) => text.startsWith("result "))!.slice("result ".length));
}

describe("storage cases sandbox", () => {
  test("an upload paused and resumed twice arrives whole", async () => {
    expect(await run(CASES, "live-resume")).toEqual(["success", 2, true]);
  }, 60_000);

  test("an upload canceled with one slice left leaves no object", async () => {
    expect(await run(CASES, "live-cancel")).toEqual([
      437_856,
      true,
      "storage/canceled",
      "canceled",
      "storage/object-not-found",
    ]);
  }, 60_000);

  test("list pages follow their token and listAll reads them all", async () => {
    expect(await run(CASES, "live-list")).toEqual([2, true, true, ["a.txt", "b.txt", "c.txt"], ["inner"], 0]);
  }, 60_000);

  test("strings, ranges, metadata, empty objects and checksums work on a server", async () => {
    expect(await run(CASES, "live-reads")).toEqual([
      "text/css",
      { who: "test" },
      "no-store",
      "hello",
      "hello world",
      0,
      0,
      "storage/invalid-checksum",
    ]);
  }, 60_000);

  test("a file goes up and comes down", async () => {
    expect(await run(FILES, "round-trip")).toEqual(["success", 700_000, "success", 700_000, true]);
  }, 60_000);
});
