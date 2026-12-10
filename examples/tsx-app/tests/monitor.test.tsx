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
    await app.waitFor("text:/^rejected=(?!a listener failed).* recorded=1 heard=1$/");
  });

  test("event ids do not need the browser's secure-context crypto", async () => {
    const app = await open(ENTRY, { clock: {} });
    await app.press("id:ids");
    await app.waitFor("text:/^ids: net-[a-z0-9]+-1 net-[a-z0-9]+-2$/");
  });
});
