import { describe, expect, open, test } from "nsh/test";
import type { App } from "nsh/test";

const ENTRY = "./perf-app.tsx";
const TODOS = "http://127.0.0.1:19000/todos.json";
const SINK = "http://127.0.0.1:18742/collect";

const TODO_BODY = JSON.stringify([{ id: 1, title: "one" }]);

describe("perf/monitor", () => {
  test("instrumentFetch records every field of a fetched event", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      network: {
        [`GET ${TODOS}`]: {
          status: 200,
          headers: { "content-length": String(TODO_BODY.length) },
          body: TODO_BODY,
        },
        [`POST ${TODOS}`]: { status: 201, body: { ok: true } },
      },
    });
    await app.press("id:fetch");
    await app.waitFor(
      `text:/fetch event: GET ${TODOS.replaceAll(".", "\\.")} host=127\\.0\\.0\\.1:19000 path=/todos\\.json` +
        ` status=200 dur=[0-9.]+ ttfb=[0-9.]+ req=null res=${TODO_BODY.length} err=null initiator=firebase-fetch/`,
    );
    await app.press("id:fetch-post");
    await app.waitFor(
      `text:/post event: POST ${TODOS.replaceAll(".", "\\.")} .* status=201 .* req=11 .* initiator=firebase-fetch/`,
    );
  });

  test("a delayed response times on the manual clock", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      network: {
        [`GET ${TODOS}`]: { status: 200, headers: { "content-length": "2" }, body: "[]", delay: 120 },
      },
    });
    await app.press("id:fetch");
    await app.clock!.fastForward(120);
    await app.waitFor("text:/dur=120\\.0 ttfb=120\\.0/");
  });

  test("a failed exchange records an error event with no status", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:fetch-fail");
    await app.waitFor(
      "text:/fail event: GET http://127\\.0\\.0\\.1:19000/missing\\.json host=127\\.0\\.0\\.1:19000" +
        " path=/missing\\.json status=null dur=[0-9.]+ ttfb=null req=null res=null err=set initiator=firebase-fetch/",
    );
  });

  test("the ring evicts the oldest past the capacity", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:ring");
    await app.waitFor("text:ring: 3 kept first=e3 last=e5");
  });

  test("aggregates compute count, errorRate, p50 and p95 per host and path", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:agg");
    await app.waitFor(
      "text:agg: api.test n=4 err=0.25 p50=200 p95=900 list.n=3 list.p50=200 cdn=120",
    );
  });

  test("the view model sorts slowest first and filters", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:rows");
    await app.waitFor("text:rows: d,b,e,c,a");
    await app.press("id:rows-slow");
    await app.waitFor("text:rows: d,b,e,c");
    await app.press("id:rows-path");
    await app.waitFor("text:rows: b,e,a");
  });

  test("a trace records its metric, attribute and clock duration", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      network: { [`POST ${SINK}`]: { status: 200, body: { ok: true } } },
    });
    await app.press("id:trace-start");
    await app.waitFor("text:trace: started");
    await app.clock!.fastForward(120);
    await app.press("id:trace-stop");
    await app.waitFor("text:trace: name=screen-load dur=120.0 fp=80 screen=monitor");
  });

  test("an HTTP metric builds from a monitor event and flushes as one ndjson line", async () => {
    let sinkBody: string | null = null;
    const app: App = await open(ENTRY, {
      clock: {},
      network: {
        [`POST ${SINK}`]: (request) => {
          sinkBody = request.body ?? null;
          return { status: 200, body: { ok: true } };
        },
      },
    });
    await app.press("id:queue");
    await app.waitFor("text:queue: queued=1");
    expect(app.requests().map((request) => request.url)).toEqual([]);
    await app.press("id:flush");
    await app.waitFor("text:flush: ok queued=0");
    expect(app.requests().map((request) => request.url)).toEqual([SINK]);
    expect(sinkBody).toContain('"type":"http"');
    expect(sinkBody).toContain('"host":"api.test"');
    expect(sinkBody).toContain('"path":"/queued"');
    expect(sinkBody).not.toContain("\n");
  });

  test("a host that handles no metrics falls back to the transport", async () => {
    let sinkBodies: string[] = [];
    const app: App = await open(ENTRY, {
      clock: {},
      host: {
        handlers: {
          "firebase.perf.startTrace": () => ({ id: "unused" }),
        },
      },
      network: {
        [`POST ${SINK}`]: (request) => {
          sinkBodies.push(request.body ?? "");
          return { status: 200, body: { ok: true } };
        },
      },
    });
    await app.press("id:metric-tiered");
    await app.waitFor("text:/metric: tiered records=[0-9]+/");
    expect(app.host.posts()).toEqual([]);
    expect(sinkBodies).toEqual([]);
    await app.press("id:flush");
    await app.waitFor("text:flush: ok queued=0");
    expect(sinkBodies).toHaveLength(1);
    expect(sinkBodies[0]).toContain('"host":"127.0.0.1:19000"');
    expect(sinkBodies[0]).toContain('"initiator":"firebase-fetch"');
  });

  test("with firebase.perf.* handlers played, the trace and metric calls cross", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      host: {
        handlers: {
          "firebase.perf.startTrace": ({ name }: { name: string }) => ({ id: `native-${name}` }),
          "firebase.perf.stopTrace": ({ id }: { id: string }) => ({ stopped: id }),
          "firebase.perf.recordHttpMetric": () => "recorded",
        },
      },
    });
    await app.press("id:metric-tiered");
    await app.waitFor("text:/metric: tiered records=[0-9]+/");
    expect(app.host.posts()).toEqual([]);
    expect(perfCalls(app)).toEqual([
      {
        name: "firebase.perf.recordHttpMetric",
        data: {
          url: "http://127.0.0.1:19000/todos.json",
          method: "GET",
          status: 200,
          startedAtMs: 1,
          durationMs: 120,
          responseBytes: 24,
        },
      },
    ]);

    await app.press("id:trace-start");
    await app.waitFor("text:trace: started");
    await app.press("id:trace-stop");
    await app.waitFor("text:/trace: name=screen-load dur=[0-9.]+ fp=80 screen=monitor/");
    expect(perfCalls(app).slice(1)).toEqual([
      { name: "firebase.perf.startTrace", data: { name: "screen-load" } },
      {
        name: "firebase.perf.stopTrace",
        data: {
          id: "native-screen-load",
          metrics: { first_paint: 80 },
          attributes: { screen: "monitor" },
        },
      },
    ]);
  });

  test("a failing native call reaches the caller and reaches no transport", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      host: {
        handlers: {
          "firebase.perf.recordHttpMetric": () => {
            throw new Error("the SDK refused");
          },
        },
      },
    });
    await app.press("id:metric-tiered");
    await app.waitFor("text:/^metric: core\\/host-error/");
    expect(app.requests()).toEqual([]);
  });

  test("traces and metrics keep their limits, stop once and hide secrets", async () => {
    const app: App = await open(ENTRY, { clock: {} });
    await app.press("id:limits");
    await app.waitUntil(() => app.texts().some((text) => text.startsWith("limits: ")));
    const text = app.texts().find((line) => line.startsWith("limits: ")) ?? "";
    expect(JSON.parse(text.slice("limits: ".length))).toEqual({
      stopBeforeStart: "core/invalid-argument",
      sixthAttribute: "core/invalid-argument",
      longName: "core/invalid-argument",
      longValue: "core/invalid-argument",
      badMethod: "core/invalid-argument",
      sameRecord: true,
      records: 2,
      metric: 3,
      url: "http://api.test/secret",
      screen: "core/unavailable",
      collection: "core/unavailable",
    });
  });

  test("a measured fetch times the request and keeps its answer", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      platform: "android",
      network: {
        [`GET ${TODOS}?key=secret`]: {
          status: 200,
          headers: { "content-length": "2", "content-type": "application/json" },
          body: "[]",
          delay: 120,
        },
      },
    });
    await app.press("id:measured");
    await app.clock!.fastForward(120);
    await app.waitFor(`text:measured: [] GET ${TODOS} 200 120 2`);
  });

  test("a measured fetch that fails keeps its own error", async () => {
    const app: App = await open(ENTRY, { clock: {}, platform: "android" });
    await app.press("id:measured");
    await app.waitFor("text:/^measured: failed, recorded null/");
  });
});

function perfCalls(app: App) {
  return app.host.calls().filter((call) => call.name.startsWith("firebase.perf."));
}
