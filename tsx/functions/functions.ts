import type { FirebaseApp, FirebaseTier } from "../core";
import { CODES, FirebaseError, toFirebaseError } from "../core/error";
import { requestText } from "../core/http";
import {
  callableUrl,
  defaultFunctionsConfig,
  resultFromResponse,
  FUNCTIONS_EMULATOR_PORT,
  NATIVE_CALL,
  type FunctionsConfig,
  type FunctionsEmulatorEndpoint,
} from "./wire";

export type TokenProvider = () => string | null;

export type HttpsCallable = (data?: unknown) => Promise<unknown>;

export class Functions {
  private readonly tier: FirebaseTier;
  private readonly projectId: string;
  private config: Required<Pick<FunctionsConfig, "region">> & FunctionsConfig;
  private auth: TokenProvider | null = null;

  constructor(app: FirebaseApp, config?: FunctionsConfig) {
    this.tier = app.tier;
    this.projectId = app.options.projectId;
    const defaults = defaultFunctionsConfig();
    this.config = {
      region: config?.region ?? defaults.region,
      emulator: config && "emulator" in config ? config.emulator : defaults.emulator,
    };
  }

  withAuth(auth: TokenProvider): Functions {
    this.auth = auth;
    return this;
  }

  connectFunctionsEmulator(host?: string, port: number = FUNCTIONS_EMULATOR_PORT): void {
    const endpoint: FunctionsEmulatorEndpoint = { port };
    if (host !== undefined) endpoint.host = host;
    this.config.emulator = endpoint;
  }

  callableUrl(name: string): string {
    return callableUrl(this.config, this.projectId, name);
  }

  httpsCallable(name: string): HttpsCallable {
    return (data?: unknown) => this.call(name, data);
  }

  async call(name: string, data?: unknown): Promise<unknown> {
    if (this.tier.kind === "native") return this.callNative(name, data ?? null);
    return this.callOverFetch(name, data);
  }

  private async callNative(name: string, data: unknown): Promise<unknown> {
    try {
      const payload = await this.tier.call(NATIVE_CALL, { name, data });
      if (payload && typeof payload === "object" && "result" in (payload as object)) {
        return (payload as { result: unknown }).result;
      }
      throw new FirebaseError(CODES.hostError, "firebase.functions.call returned no `result`");
    } catch (error) {
      throw toFirebaseError(error);
    }
  }

  private async callOverFetch(name: string, data: unknown): Promise<unknown> {
    const body = JSON.stringify({ data: data === undefined ? null : data });
    const headers: Record<string, string> = { "Content-Type": "application/json" };
    const token = this.auth?.();
    if (token) headers.Authorization = `Bearer ${token}`;
    const response = await requestText(this.callableUrl(name), {
      method: "POST",
      headers,
      body,
    });
    return resultFromResponse(response.status, response.text);
  }
}
