import { describe, expect, open, test } from "nsh/test";
import type { App, StubRequest } from "nsh/test";

const ENTRY = "../storage-app.tsx";

const OBJECT_BASE = "http://127.0.0.1:19199/v0/b/demo-nsh.firebasestorage.app";

function header(request: StubRequest, name: string): string | undefined {
  const lower = name.toLowerCase();
  const found = Object.keys(request.headers).find((key) => key.toLowerCase() === lower);
  return found === undefined ? undefined : request.headers[found];
}

describe("storage sandbox", () => {
  test("uploads the fixture with progress, reads its URL, downloads and deletes it", async () => {
    const app: App = await open(ENTRY, { network: "live" });
    await app.press("id:st-sandbox");
    await app.waitFor("text:st: sandbox ok size=36 roundtrip=true token=true");
    expect(app.texts().some((text) => text.endsWith("36/36 done"))).toBe(true);
    const requests = app.requests();
    expect(
      requests.filter((request) => header(request, "X-Goog-Upload-Command") === "start").length,
    ).toBe(1);
    expect(
      requests.every(
        (request) =>
          request.url.startsWith(OBJECT_BASE) ||
          request.url.startsWith("http://127.0.0.1:19199/upload/"),
      ),
    ).toBe(true);
  });
});
