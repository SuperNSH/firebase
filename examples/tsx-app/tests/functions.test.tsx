import { describe, expect, open, test } from "nsh/test";
import type { App, StubRequest, StubResponse } from "nsh/test";

const ENTRY = "./functions-app.tsx";

const BASE = "http://127.0.0.1:15001/demo-nsh/us-central1";
const url = (name: string) => `${BASE}/${name}`;
const NATIVE_CALL = "firebase.functions.call";

function json(status: number, body: unknown): StubResponse {
  return { status, body: JSON.stringify(body) };
}

function wireRoutes(): Record<string, (request: StubRequest) => StubResponse> {
  return {
    [`POST ${url("add")}`]: (request: StubRequest) =>
      (request.body ?? "").includes('"a":1')
        ? json(200, { result: { sum: 3 } })
        : json(400, {
            error: { status: "INVALID_ARGUMENT", message: "a and b must be numbers" },
          }),
    [`POST ${url("ping")}`]: () => json(200, { result: { pong: true, sent: null } }),
    [`POST ${url("weird")}`]: () => json(200, { error: { status: "WEIRD", message: "m" } }),
    [`POST ${url("missing")}`]: () => ({
      status: 404,
      body: "Function us-central1-missing does not exist, valid functions are: ping, add",
    }),
    [`POST ${url("details")}`]: () =>
      json(400, {
        error: { status: "FAILED_PRECONDITION", message: "no", details: { quota: 9 } },
      }),
    [`POST ${url("legacy")}`]: () => json(200, { data: { old: 1 } }),
  };
}

function header(request: StubRequest, name: string): string | undefined {
  const lower = name.toLowerCase();
  const found = Object.keys(request.headers).find((key) => key.toLowerCase() === lower);
  return found === undefined ? undefined : request.headers[found];
}

describe("functions", () => {
  test("the request speaks the callable wire protocol and maps the result", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: wireRoutes() });
    await app.press("id:fn-add");
    await app.waitFor('text:/^fn: add ok \\{"sum":3\\}$/');

    const requests = app.requests();
    expect(requests.length).toBe(1);
    expect(requests[0].method).toBe("POST");
    expect(requests[0].url).toBe(url("add"));
    expect(header(requests[0], "Content-Type")).toBe("application/json");
    expect(JSON.parse(requests[0].body ?? "{}")).toEqual({ data: { a: 1, b: 2 } });
  });

  test("absent data is null in the body", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: wireRoutes() });
    await app.press("id:fn-ping");
    await app.waitFor('text:/^fn: ping ok \\{"pong":true,"sent":null\\}$/');

    const requests = app.requests();
    expect(requests.length).toBe(1);
    expect(requests[0].url).toBe(url("ping"));
    expect(JSON.parse(requests[0].body ?? "{}")).toEqual({ data: null });
  });

  test("a backend error maps to the functions code with its message", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: wireRoutes() });
    await app.press("id:fn-bad-add");
    await app.waitFor(
      "text:/^fn: add err functions\\/invalid-argument: a and b must be numbers \\[400\\]$/",
    );
  });

  test("an unknown canonical status is internal, read even on a 200", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: wireRoutes() });
    await app.press("id:fn-weird");
    await app.waitFor(
      "text:/^fn: weird err functions\\/internal: Unknown backend error status: WEIRD \\[200\\]$/",
    );
  });

  test("the emulator's missing function is functions/not-found", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: wireRoutes() });
    await app.press("id:fn-missing");
    await app.waitFor("text:/^fn: missing err functions\\/not-found: not-found \\[404\\]$/");
  });

  test("the wire's optional error.details reaches the error", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: wireRoutes() });
    await app.press("id:fn-details");
    await app.waitFor(
      'text:/^fn: details err functions\\/failed-precondition: no \\[400\\] details=\\{"quota":9\\}$/',
    );
  });

  test("a data-shaped answer maps too: data is read before result", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: wireRoutes() });
    await app.press("id:fn-legacy");
    await app.waitFor('text:/^fn: legacy ok \\{"old":1\\}$/');
  });

  test("an embedding host is never asked to make the call", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      network: wireRoutes(),
      host: { handlers: { [NATIVE_CALL]: async () => ({ result: "from the host" }) } },
    });
    await app.press("id:fn-add");
    await app.waitFor('text:/^fn: add ok \\{"sum":3\\}$/');
    expect(app.host.calls().filter((call) => call.name === NATIVE_CALL)).toEqual([]);
  });

  const slowRoute = { [`POST ${url("slow")}`]: () => ({ ...json(200, { result: 1 }), delay: 600_000 }) };

  test("a call gives up after 70 seconds", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: slowRoute });
    await app.press("id:fn-slow");
    await app.clock!.runFor(69_000);
    expect(app.texts()).toContain("fn: ready");
    await app.clock!.runFor(2_000);
    expect(app.texts()).toContain("fn: slow err functions/deadline-exceeded: the function did not answer in time");
  });

  test("a call keeps its own timeout", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: slowRoute });
    await app.press("id:fn-timeout");
    await app.waitFor("text:/^fn: timeout err functions\\/deadline-exceeded/", { timeout: 4000 });
  });

  test("an aborted call is cancelled", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: slowRoute });
    await app.press("id:fn-abort");
    await app.waitFor("text:/^fn: abort err functions\\/cancelled: the call was cancelled$/");
  });

  const chunk = (message: unknown) => `data: ${JSON.stringify({ message })}\n\n`;
  const streamRoute = (end: { parts?: { body: string; delay: number }[]; open?: boolean }) => ({
    [`POST ${url("count")}`]: () => ({ status: 200, body: chunk(1), ...end }),
  });

  test("a stream gives its messages, then its result", async () => {
    const parts = [
      { body: chunk(2), delay: 1500 },
      { body: 'data: {"result":{"total":2}}\n\n', delay: 1500 },
    ];
    const app: App = await open(ENTRY, { clock: {}, network: streamRoute({ parts }) });
    await app.press("id:fn-count");
    await app.waitFor('text:/^fn: count ok \\{"chunks":\\[1,2\\],"data":\\{"total":2\\}\\}$/');
    const [request] = app.requests();
    expect(header(request, "Accept")).toBe("text/event-stream");
    expect(JSON.parse(request.body ?? "{}")).toEqual({ data: { to: 3 } });
  });

  test("a stream may run longer than its timeout while messages come", async () => {
    const parts = [
      { body: chunk(2), delay: 1500 },
      { body: 'data: {"result":3}\n\n', delay: 1500 },
    ];
    const app: App = await open(ENTRY, { clock: {}, network: streamRoute({ parts }) });
    await app.press("id:fn-silent");
    await app.waitFor('text:/^fn: silent ok \\{"chunks":\\[1,2\\],"data":3\\}$/');
  });

  test("a stream that goes silent is past its deadline", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: streamRoute({ open: true }) });
    await app.press("id:fn-silent");
    await app.waitFor("text:/^fn: silent err functions\\/deadline-exceeded: the function went silent$/");
  });

  test("leaving a stream cancels its call", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: streamRoute({ open: true }) });
    await app.press("id:fn-break");
    await app.waitFor('text:/^fn: break ok \\{"chunks":\\[1\\],"ending":"functions\\/cancelled"\\}$/');
  });

  test("aborting a stream fails its messages and its result", async () => {
    const app: App = await open(ENTRY, { clock: {}, network: streamRoute({ open: true }) });
    await app.press("id:fn-stream-abort");
    await app.waitFor(
      'text:/^fn: stream-abort ok \\{"chunks":\\[1,"functions\\/cancelled"\\],"ending":"functions\\/cancelled"\\}$/',
    );
  });

  test("a region, a custom domain and an emulator choose the URL", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:fn-urls");
    const urls = [
      "https://us-central1-my-proj.cloudfunctions.net/f",
      "https://europe-west1-my-proj.cloudfunctions.net/f",
      "https://api.example.com/v1/f",
      "http://127.0.0.1:5001/my-proj/us-central1/f",
      true,
    ];
    await app.waitUntil(() => app.texts().includes(`fn: urls ok ${JSON.stringify(urls)}`));
  });
});
