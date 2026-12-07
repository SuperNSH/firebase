import { describe, expect, open, test } from "nsh/test";
import type { App } from "nsh/test";

const ENTRY = "../auth-app.tsx";
const EMULATOR = "http://127.0.0.1:19099/";

describe("auth sandbox (emulator suite)", () => {
  test("signs up, signs in, refreshes and reads the user back", async () => {
    const app: App = await open(ENTRY, { network: "live" });
    await app.press("id:signup");
    await app.waitFor("text:/signup: (ok|exists)/");
    await app.press("id:signin");
    await app.waitFor("text:/signin: ok .+/");
    await app.waitFor("text:/user: .+ email=demo@demo-nsh.test .+/");
    await app.press("id:refresh-now");
    await app.waitFor("text:/refresh: ok .+/");
    await app.press("id:custom");
    await app.waitFor("text:/custom: auth\\/invalid-custom-token/");
    await app.press("id:reauth");
    await app.waitFor("text:/restored: user: .+ email=demo@demo-nsh.test .+/");
    for (const request of app.requests()) {
      expect(request.url.startsWith(EMULATOR)).toBe(true);
    }
  });
});
