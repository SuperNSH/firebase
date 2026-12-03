import { expect, open, test } from "nsh/test";

const COLLECTOR = "http://127.0.0.1:18742";

const collectorRoutes = {
  [`GET ${COLLECTOR}/slow?ms=1200`]: {
    status: 200,
    headers: { "content-length": "2" },
    body: "ok",
    delay: 1200,
  },
  [`GET ${COLLECTOR}/health`]: { status: 200, body: { ok: true } },
  [`GET ${COLLECTOR}/assert?contains=demo&count=0`]: {
    status: 200,
    body: { ok: true, count: null, matches: 0 },
  },
  [`POST ${COLLECTOR}/collect`]: { status: 200, body: { ok: true, appended: 1, total: 1 } },
};

function evidencePath(name: string): string {
  return new URL(`../../../docs/evidence/perfmon/${name}`, import.meta.url).pathname;
}

test("the monitor screen, slowest call on top, in both appearances", async () => {
  const app = await open("../App.tsx", { colorScheme: "light", network: collectorRoutes });

  await app.press("id:row-monitor");
  await app.waitFor("id:page-monitor");
  await app.waitFor("id:call-0 >> text:/\\/slow/");
  await app.waitFor("text:/[1-9][0-9]{3} ms/");
  await app.waitFor("text:/[1-9] ms/");
  expect(app.count("id:call-0")).toBe(1);
  await app.press("id:filter-errors");
  await app.waitFor("text:No calls match this filter.");
  await app.press("id:filter-all");
  await app.waitFor("id:call-0 >> text:/\\/slow/");
  await app.screenshot(evidencePath("monitor-light.png"));

  await app.setColorScheme("dark");
  await app.screenshot(evidencePath("monitor-dark.png"));
});
