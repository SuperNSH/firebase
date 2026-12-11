import { type Probe } from "./call";

export const perf: Probe<"perf"> = {
  "firebase.perf.startTrace": { name: "probe" },
  "firebase.perf.stopTrace": { id: "none" },
  "firebase.perf.startHttpMetric": { url: "https://example.com/", method: "GET" },
  "firebase.perf.stopHttpMetric": { id: "none" },
  "firebase.perf.setCollectionEnabled": { enabled: false },
  "firebase.perf.isCollectionEnabled": {},
  "firebase.perf.setInstrumentationEnabled": { enabled: false },
  "firebase.perf.startScreenTrace": { name: "probe" },
  "firebase.perf.stopScreenTrace": { id: "none" },
  "firebase.perf.recordHttpMetric": { url: "https://example.com/", method: "GET", status: 200, durationMs: 1 },
};
