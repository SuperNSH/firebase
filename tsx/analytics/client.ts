import { type FirebaseApp, getApp } from "../core/app";
import { CODES, FirebaseError } from "../core/error";
import { isNativeSupported } from "../core/native";
import { type Analytics, NativeAnalytics } from "./native";
import { QueuedAnalytics } from "./queue";
import { CollectorTransport, MeasurementProtocolTransport } from "./transport";
import {
  type AnalyticsConfig,
  DEFAULT_FLUSH_INTERVAL_MS,
  DEFAULT_MAX_BATCH_SIZE,
  DEFAULT_MAX_QUEUE_SIZE,
  DEFAULT_MAX_RETRIES,
  DEFAULT_RETRY_BASE_MS,
  DEFAULT_RETRY_MAX_MS,
  type ResolvedAnalyticsConfig,
  type Transport,
} from "./types";

function transportOf(config: AnalyticsConfig): Transport | undefined {
  if (config.transport) return config.transport;
  if (config.mp) {
    const { apiSecret, measurementId, baseUrl } = config.mp;
    return new MeasurementProtocolTransport(apiSecret, measurementId, baseUrl);
  }
  return config.collector ? new CollectorTransport(config.collector.endpoint) : undefined;
}

function resolveConfig(config: AnalyticsConfig, transport: Transport): ResolvedAnalyticsConfig {
  const resolved: ResolvedAnalyticsConfig = {
    transport,
    forcePure: config.forcePure ?? false,
    flushIntervalMs: config.flushIntervalMs ?? DEFAULT_FLUSH_INTERVAL_MS,
    maxBatchSize: config.maxBatchSize ?? DEFAULT_MAX_BATCH_SIZE,
    maxQueueSize: config.maxQueueSize ?? DEFAULT_MAX_QUEUE_SIZE,
    retryBaseMs: config.retryBaseMs ?? DEFAULT_RETRY_BASE_MS,
    retryMaxMs: config.retryMaxMs ?? DEFAULT_RETRY_MAX_MS,
    maxRetries: config.maxRetries ?? DEFAULT_MAX_RETRIES,
  };
  if (resolved.maxBatchSize < 1 || resolved.maxBatchSize > 25) {
    throw new FirebaseError(
      CODES.invalidArgument,
      "maxBatchSize must be between 1 and 25 (the Measurement Protocol's per-request limit)",
    );
  }
  if (resolved.maxQueueSize < resolved.maxBatchSize) {
    throw new FirebaseError(
      CODES.invalidArgument,
      "maxQueueSize must hold at least one batch",
    );
  }
  return resolved;
}

const clients = new WeakMap<FirebaseApp, Analytics>();

export function getAnalytics(app: FirebaseApp = getApp(), config: AnalyticsConfig = {}): Analytics {
  const transport = transportOf(config);
  if (!transport) {
    const existing = clients.get(app);
    if (existing) return existing;
    const native = new NativeAnalytics();
    clients.set(app, native);
    return native;
  }
  const prefersNative = config.mp !== undefined && config.transport === undefined && config.forcePure !== true;
  const client = new QueuedAnalytics(
    app,
    resolveConfig(config, transport),
    config.storage,
    prefersNative ? new NativeAnalytics() : null,
  );
  clients.set(app, client);
  return client;
}

export function initializeAnalytics(app: FirebaseApp, config: AnalyticsConfig = {}): Analytics {
  return getAnalytics(app, config);
}

export function isSupported(): Promise<boolean> {
  return isNativeSupported("firebase.analytics.logEvent");
}
