import { open, test } from "nsh/test";
import type { App } from "nsh/test";

const ENTRY = "../firestore-sandbox-app.tsx";

test("writes, reads, queries and deletes against the emulator", async () => {
  const app: App = await open(ENTRY, { network: "live" });
  await app.waitFor("text:ready");

  await app.press("id:sb-set");
  await app.waitFor("text:sb-set: ok");
  await app.press("id:sb-get");
  await app.waitFor('text:sb-get: exists=true data={"n":1}');

  await app.press("id:sb-add");
  await app.waitFor("text:sb-add: ok");

  await app.press("id:sb-query");
  await app.waitFor("text:sb-query: has-one=true");

  await app.press("id:sb-delete");
  await app.waitFor("text:sb-delete: ok");
  await app.press("id:sb-get-gone");
  await app.waitFor("text:sb-get-gone: exists=false data=none");
});
