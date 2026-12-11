import { type FirebaseApp, getApp, isNativeSupported } from "../core";
import type { NetworkEvent } from "../monitor";
import type { HttpMetric } from "./metric";
import { Perfmon, START_TRACE } from "./perfmon";
import { type HttpMetricRecord, httpMetricRecord } from "./records";
import type { ScreenTrace, Trace } from "./trace";

export interface PerformanceSettings {
  dataCollectionEnabled?: boolean;
  instrumentationEnabled?: boolean;
}

const perfmons = new WeakMap<FirebaseApp, Perfmon>();

export function getPerformance(app: FirebaseApp = getApp()): Perfmon {
  const existing = perfmons.get(app);
  if (existing) return existing;
  const perfmon = new Perfmon();
  perfmons.set(app, perfmon);
  return perfmon;
}

export async function initializePerformance(
  app: FirebaseApp = getApp(),
  settings: PerformanceSettings = {},
): Promise<Perfmon> {
  const perfmon = getPerformance(app);
  const { dataCollectionEnabled, instrumentationEnabled } = settings;
  if (dataCollectionEnabled !== undefined) await perfmon.setPerformanceCollectionEnabled(dataCollectionEnabled);
  if (instrumentationEnabled !== undefined) await perfmon.setInstrumentationEnabled(instrumentationEnabled);
  return perfmon;
}

export function trace(perfmon: Perfmon, name: string): Trace {
  return perfmon.trace(name);
}

export function httpMetric(event: NetworkEvent): HttpMetricRecord;
export function httpMetric(perfmon: Perfmon, url: string, method: string): HttpMetric;
export function httpMetric(
  source: NetworkEvent | Perfmon,
  url = "",
  method = "GET",
): HttpMetricRecord | HttpMetric {
  return source instanceof Perfmon ? source.httpMetric(url, method) : httpMetricRecord(source);
}

export function newScreenTrace(perfmon: Perfmon, name: string): ScreenTrace {
  return perfmon.screenTrace(name);
}

export function startScreenTrace(perfmon: Perfmon, name: string): Promise<ScreenTrace> {
  return perfmon.startScreenTrace(name);
}

export function setPerformanceCollectionEnabled(perfmon: Perfmon, enabled: boolean): Promise<void> {
  return perfmon.setPerformanceCollectionEnabled(enabled);
}

export function isPerformanceCollectionEnabled(perfmon: Perfmon): Promise<boolean> {
  return perfmon.isPerformanceCollectionEnabled();
}

export function setInstrumentationEnabled(perfmon: Perfmon, enabled: boolean): Promise<void> {
  return perfmon.setInstrumentationEnabled(enabled);
}

export function isSupported(): Promise<boolean> {
  return isNativeSupported(START_TRACE);
}
