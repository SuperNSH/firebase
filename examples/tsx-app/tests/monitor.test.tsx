import { describe, open, test } from "nsh/test";

const ENTRY = "./monitor-app.tsx";
const TODOS = "http://127.0.0.1:19000/todos.json";

describe("monitor", () => {
  test("a listener that throws neither fails the fetch nor silences the others", async () => {
    const app = await open(ENTRY, {
      clock: {},
      network: { [`GET ${TODOS}`]: { status: 200, body: "[]" } },
    });
    await app.press("id:fetch");
    await app.waitFor("text:status=200 recorded=1 heard=1");
  });

  test("a failed fetch keeps its own error when a listener throws", async () => {
    const app = await open(ENTRY, { clock: {} });
    await app.press("id:fetch");
    await app.waitFor("text:rejected=network recorded=1 heard=1");
  });

  test("event ids do not need the browser's secure-context crypto", async () => {
    const app = await open(ENTRY, { clock: {} });
    await app.press("id:ids");
    await app.waitFor("text:/^ids: net-[a-z0-9]+-1 net-[a-z0-9]+-2$/");
  });

  test("a recorded url keeps no credentials or query, and an empty body is 0 bytes", async () => {
    const app = await open(ENTRY, {
      clock: {},
      network: { [`GET ${TODOS}?key=secret`]: { status: 200, headers: { "content-length": "0" }, body: "" } },
    });
    await app.press("id:secret");
    await app.waitFor(`text:secret: ${TODOS} 0 https://a.test:99/me@home /relative`);
  });
});
