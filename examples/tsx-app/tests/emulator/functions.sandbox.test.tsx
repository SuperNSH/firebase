import { describe, expect, open, test } from "nsh/test";
import type { App } from "nsh/test";

const ENTRY = "../functions-app.tsx";

const BASE = "http://127.0.0.1:15001/demo-nsh/us-central1";

describe("functions sandbox", () => {
  test("pings, adds and misses over the live emulator", async () => {
    const app: App = await open(ENTRY, { network: "live" });
    await app.press("id:fn-sandbox");
    await app.waitFor(
      "text:/^fn: sandbox ok ping\\(pong=true,from=sandbox\\) add\\(sum=5\\) missing\\(err=functions\\/not-found\\)$/",
      { timeout: 60000 },
    );
    const requests = app.requests();
    expect(requests.length).toBe(3);
    expect(
      requests.every((request) => request.url.startsWith(`${BASE}/`)),
    ).toBe(true);
    expect(
      requests.map((request) => request.url.slice(BASE.length + 1)),
    ).toEqual(["ping", "add", "missing"]);
  });
});
