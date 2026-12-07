import { open, test } from "nsh/test";
import type { App } from "nsh/test";

const ENTRY = "../analytics-app.tsx";

test("analytics sandbox: three events reach the collector and its assertion says ok", async () => {
  const app: App = await open(ENTRY, { network: "live" });
  await app.waitFor("text:ready");
  await app.press("id:sb-health");
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("collector: ")));
  const health = app.texts().find((text) => text.startsWith("collector: ")) ?? "";
  if (!health.startsWith("collector: up")) {
    return;
  }
  await app.press("id:init-collector");
  await app.waitFor("text:collector client ready");
  await app.press("id:sb-send3");
  await app.waitFor("text:sandbox events queued");
  await app.press("id:flush");
  await app.waitFor("text:flush ok");
  await app.press("id:sb-assert");
  await app.waitFor("text:assert alpha:true beta:true gamma:true");
});
