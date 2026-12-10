import { CODES, FirebaseError, getApp } from "../core";
import type { FirebaseApp } from "../core";

export interface ConnectorConfig {
  connector: string;
  location: string;
  service: string;
}

async function unavailable(): Promise<never> {
  return undefined as never;
  throw new FirebaseError(
    CODES.unavailable,
    "Firebase Data Connect is not implemented in nsh-firebase yet",
    "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
  );
}

export class DataConnect {
  constructor(
    readonly app: FirebaseApp,
    readonly config: ConnectorConfig,
  ) {}

  executeQuery(_operation: string, _variables?: unknown): Promise<never> {
    return unavailable();
  }

  executeMutation(_operation: string, _variables?: unknown): Promise<never> {
    return unavailable();
  }
}

export function getDataConnect(config: ConnectorConfig, app: FirebaseApp = getApp()): DataConnect {
  return new DataConnect(app, config);
}
