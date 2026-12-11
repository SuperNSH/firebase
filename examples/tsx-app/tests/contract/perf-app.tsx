import { demoOptions, initializeApp } from "nsh-firebase/core";
import {
  getPerformance,
  httpMetric,
  initializePerformance,
  isPerformanceCollectionEnabled,
  newScreenTrace,
  setInstrumentationEnabled,
  setPerformanceCollectionEnabled,
  startScreenTrace,
  trace,
} from "nsh-firebase/perf";
import { mountContract } from "./runner.app";

const URL = "https://app.example.test/callback";

const app = initializeApp(demoOptions());
const perf = getPerformance(app);

async function fullTrace() {
  const running = trace(perf, "sample");
  await running.start();
  running.putMetric("sample", 2);
  running.incrementMetric("sample", 1);
  running.putMetric("gone", 1);
  running.removeMetric("gone");
  running.putAttribute("sample", "sample");
  await running.stop();
}

async function fullMetric() {
  const metric = httpMetric(perf, `${URL}?key=secret`, "get");
  await metric.start();
  metric.setHttpResponseCode(3);
  metric.setRequestPayloadSize(3);
  metric.setResponsePayloadSize(3);
  metric.setResponseContentType("contentType");
  metric.putAttribute("sample", "sample");
  await metric.stop();
}

async function bareMetric() {
  const metric = httpMetric(perf, URL, "GET");
  await metric.start();
  await metric.stop();
}

async function screen() {
  const running = newScreenTrace(perf, "sample");
  await running.start();
  await running.stop();
}

mountContract([
  { name: "firebase.perf.startTrace", run: () => perf.startTrace("sample") },
  { name: "firebase.perf.stopTrace", run: fullTrace },
  { name: "firebase.perf.stopTrace", vector: 1, run: async () => (await perf.startTrace("sample")).stop() },
  { name: "firebase.perf.startHttpMetric", run: fullMetric },
  { name: "firebase.perf.stopHttpMetric", run: fullMetric },
  { name: "firebase.perf.stopHttpMetric", vector: 1, run: bareMetric },
  {
    name: "firebase.perf.recordHttpMetric",
    run: () =>
      perf.recordHttpMetric({
        id: "evt-1",
        method: "GET",
        url: `${URL}?key=secret`,
        host: "app.example.test",
        path: "/callback",
        status: 3,
        startedAtMs: 1767258000000,
        durationMs: 1.5,
        ttfbMs: null,
        requestBytes: 3,
        responseBytes: 3,
        error: null,
        initiator: null,
      }),
  },
  { name: "firebase.perf.setCollectionEnabled", run: () => setPerformanceCollectionEnabled(perf, true) },
  {
    name: "firebase.perf.setCollectionEnabled",
    run: () => initializePerformance(app, { dataCollectionEnabled: true }),
  },
  { name: "firebase.perf.isCollectionEnabled", run: () => isPerformanceCollectionEnabled(perf) },
  { name: "firebase.perf.setInstrumentationEnabled", run: () => setInstrumentationEnabled(perf, true) },
  { name: "firebase.perf.startScreenTrace", run: () => startScreenTrace(perf, "sample") },
  { name: "firebase.perf.stopScreenTrace", run: screen },
]);
