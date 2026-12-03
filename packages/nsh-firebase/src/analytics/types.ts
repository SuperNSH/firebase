export type ConsentStatus = "granted" | "denied";

export interface Consent {
  analyticsStorage: ConsentStatus;
  adStorage?: ConsentStatus;
  adUserData?: ConsentStatus;
  adPersonalization?: ConsentStatus;
}

export interface AnalyticsEvent {
  name: string;
  params: Record<string, string | number | boolean>;
  timestampMs: number;
}

export interface Batch {
  clientId: string;
  userId: string | null;
  userProperties: Record<string, { value: string | number | boolean }>;
  nonPersonalizedAds: boolean;
  events: AnalyticsEvent[];
}

export interface AnalyticsConfig {
  transport?: Transport;
  mp?: { baseUrl?: string; apiSecret: string; measurementId: string };
  collector?: { endpoint: string };
  forcePure?: boolean;
  flushIntervalMs?: number;
  maxBatchSize?: number;
  maxQueueSize?: number;
  retryBaseMs?: number;
  retryMaxMs?: number;
  maxRetries?: number;
  storage?: AnalyticsKeyValueStorage;
}

export const DEFAULT_FLUSH_INTERVAL_MS = 10_000;
export const DEFAULT_MAX_BATCH_SIZE = 20;
export const DEFAULT_MAX_QUEUE_SIZE = 500;
export const DEFAULT_RETRY_BASE_MS = 1_000;
export const DEFAULT_RETRY_MAX_MS = 30_000;
export const DEFAULT_MAX_RETRIES = 5;

export interface AnalyticsKeyValueStorage {
  get(key: string): string | null;
  set(key: string, value: string): void;
}

export interface Transport {
  send(batch: Batch): Promise<void>;
}

export interface ResolvedAnalyticsConfig {
  transport: Transport;
  forcePure: boolean;
  flushIntervalMs: number;
  maxBatchSize: number;
  maxQueueSize: number;
  retryBaseMs: number;
  retryMaxMs: number;
  maxRetries: number;
}
