import { expect, open, test } from "nsh/test";
import type { App } from "nsh/test";

const ENTRY = "../database-app.tsx";

async function openClient(): Promise<App> {
  return open(ENTRY, { network: "live" });
}

test("writes, reads back and receives a live update against the emulator", async () => {
  const watcher: App = await openClient();
  await watcher.waitFor("text:write watch");
  const second: App = await openClient();
  await second.waitFor("text:write watch");

  await watcher.press("id:set");
  await watcher.waitFor("text:set: ok");
  await watcher.press("id:get");
  await watcher.waitFor('text:get: {"done":false,"title":"one"}');

  await watcher.press("id:clear-watch");
  await watcher.waitFor("text:clear-watch: ok");
  await watcher.waitFor("text:/^watch: live none/");

  await second.press("id:write-watch");
  await second.waitFor("text:write-watch: ok");
  await watcher.waitFor('text:watch: live "from-second-client"');
});
