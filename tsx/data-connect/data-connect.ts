import { type FirebaseApp, getApp } from "../core";
import { withDeadline, type CallOptions } from "../core/deadline";
import { CODES, FirebaseError, toFirebaseError } from "../core/error";
import { connectSocket, requestText } from "../core/http";
import { log } from "../core/log";
import { connectEmulator, type EmulatorOptions } from "../core/options";
import { SDK_VERSION } from "../core/version";
import { type CacheSettings, QueryCache, QueryFetchPolicy } from "./cache";
import {
  codecError,
  DataConnectError,
  DataConnectErrorCode,
  DataConnectOperationError,
  errorInfo,
  isUnauthorized,
} from "./error";
import {
  ConnectorStream,
  type Operation,
  serverError,
  type ServerResponse,
  serverResponse,
  type SocketOpener,
} from "./stream";
import { canonicalJson, type Deserializer, type Serializer, toVariables } from "./values";

const OPERATION_TIMEOUT_MS = 60_000;

const UNREADABLE_USER = "unknown";

const STREAM_SERVICE = "google.firebase.dataconnect.v1.ConnectorStreamService.Connect";

export interface ConnectorConfig {
  connector: string;
  location: string;
  service: string;
}

export const CallerSDKType = { core: "core", generated: "generated" } as const;
export type CallerSDKType = (typeof CallerSDKType)[keyof typeof CallerSDKType];

export interface DataConnectSettings {
  cache?: CacheSettings;
  sdkType?: CallerSDKType;
  openSocket?: SocketOpener;
}

export interface EmulatorSettings {
  isSecure?: boolean;
  automaticHostMapping?: boolean;
}

export const DataSource = { cache: "cache", server: "server" } as const;
export type DataSource = (typeof DataSource)[keyof typeof DataSource];

export interface OperationSettings<Data, Variables> {
  serializer?: Serializer<Variables>;
  deserializer?: Deserializer<Data>;
}

export interface OperationResult<Data, Variables> {
  readonly data: Data;
  readonly source: DataSource;
  readonly ref: OperationRef<Data, Variables>;
  readonly dataConnect: FirebaseDataConnect;
}

export interface QueryResult<Data, Variables> extends OperationResult<Data, Variables> {
  readonly ref: QueryRef<Data, Variables>;
}

export interface QueryOptions extends CallOptions {
  fetchPolicy?: QueryFetchPolicy;
}

export interface QueryObserver<Data, Variables> {
  next(result: QueryResult<Data, Variables>): void;
  error?(error: FirebaseError): void;
}

interface Watcher {
  next(response: ServerResponse, source: DataSource): void;
  error(error: FirebaseError): void;
}

interface Watched {
  operation: Operation;
  watchers: Set<Watcher>;
  stop: (() => void) | null;
  last: { response: ServerResponse; source: DataSource; user: string | null } | null;
  retried: boolean;
}

export class FirebaseDataConnect {
  private readonly cache: QueryCache | null;
  private readonly watched = new Map<string, Watched>();
  private emulator: { options: EmulatorOptions; isSecure: boolean } | null = null;
  private stream: ConnectorStream;
  private user: string | null = null;

  constructor(
    readonly app: FirebaseApp,
    readonly config: ConnectorConfig,
    private readonly settings: DataConnectSettings = {},
  ) {
    const { connector, location, service } = config;
    const scope = [app.options.projectId, app.name, location, service, connector].join("/");
    this.cache = settings.cache ? new QueryCache(settings.cache, scope) : null;
    this.stream = this.newStream();
    const unlisten = app.onAuthTokenChanged((token) => {
      if (!this.setUser(userOf(token))) this.stream.refreshToken();
    });
    app.onDelete(() => {
      unlisten();
      this.stream.dispose(new FirebaseError(CODES.appDeleted, `the app \`${app.name}\` was deleted`));
      this.watched.clear();
    });
  }

  query<Data = unknown, Variables = unknown>(
    operationName: string,
    variables?: Variables | null,
    settings?: OperationSettings<Data, Variables>,
  ): QueryRef<Data, Variables> {
    return new QueryRef(this, operationName, variables, settings);
  }

  mutation<Data = unknown, Variables = unknown>(
    operationName: string,
    variables?: Variables | null,
    settings?: OperationSettings<Data, Variables>,
  ): MutationRef<Data, Variables> {
    return new MutationRef(this, operationName, variables, settings);
  }

  executeQuery<Data = unknown>(operationName: string, variables?: unknown): Promise<QueryResult<Data, unknown>> {
    return this.query<Data>(operationName, variables).execute();
  }

  executeMutation<Data = unknown>(operationName: string, variables?: unknown): Promise<OperationResult<Data, unknown>> {
    return this.mutation<Data>(operationName, variables).execute();
  }

  useDataConnectEmulator(host: string, port: number, settings: EmulatorSettings = {}): void {
    const { isSecure = false, automaticHostMapping = true } = settings;
    const options: EmulatorOptions = {
      keepLoopback: !automaticHostMapping || this.app.options.emulator?.keepLoopback,
    };
    connectEmulator({ ...this.app.options, emulator: options }, "dataConnect", { host, port });
    this.emulator = { options, isSecure };
    for (const watched of this.watched.values()) {
      watched.stop?.();
      watched.stop = null;
    }
    this.stream.dispose(new FirebaseError(CODES.cancelled, "the connection moved to the emulator"));
    this.stream = this.newStream();
    for (const watched of this.watched.values()) this.listen(watched);
  }

  async fetch(
    operation: Operation,
    isMutation: boolean,
    { timeoutMs = OPERATION_TIMEOUT_MS, signal }: CallOptions,
  ): Promise<ServerResponse> {
    const attempt = () =>
      withDeadline("the operation", timeoutMs, signal, (abort) =>
        this.stream.isConnected
          ? this.stream.execute(operation, isMutation, abort)
          : this.request(operation, isMutation, abort),
      );
    const token = await this.token();
    try {
      return await attempt();
    } catch (error) {
      if (isUnauthorized(error) && (await this.hasNewToken(token))) return attempt();
      throw toFirebaseError(error);
    }
  }

  async cached(operation: Operation, allowStale: boolean): Promise<ServerResponse | null> {
    if (!this.cache) return null;
    await this.token();
    const data = await this.cache.read(this.user, this.cacheKey(operation), allowStale);
    return data && { data, errors: [], extensions: null };
  }

  async publish(operation: Operation, response: ServerResponse, source: DataSource, user = this.user): Promise<void> {
    const impacted =
      this.cache && source === DataSource.server && response.errors.length === 0
        ? await this.cache.write(user, this.cacheKey(operation), response)
        : [];
    if (user !== this.user) return;
    const watched = this.watched.get(operation.id);
    if (watched) {
      watched.last = { response, source, user };
      for (const watcher of [...watched.watchers]) watcher.next(response, source);
    }
    for (const { operation: other } of [...this.watched.values()]) {
      if (other.id === operation.id || !impacted.includes(this.cacheKey(other))) continue;
      const fresh = await this.cached(other, true);
      if (fresh) await this.publish(other, fresh, DataSource.cache);
    }
  }

  get currentUser(): string | null {
    return this.user;
  }

  watch(operation: Operation, watcher: Watcher): () => void {
    try {
      this.app.assertActive();
    } catch (error) {
      queueMicrotask(() => watcher.error(toFirebaseError(error)));
      return () => {};
    }
    const watched = this.watched.get(operation.id) ?? { operation, watchers: new Set(), stop: null, last: null, retried: false };
    this.watched.set(operation.id, watched);
    watched.watchers.add(watcher);
    void this.greet(watched, watcher);
    if (!watched.stop) this.listen(watched);
    return () => {
      if (!watched.watchers.delete(watcher) || watched.watchers.size > 0) return;
      watched.stop?.();
      watched.stop = null;
      if (this.watched.get(operation.id) === watched) this.watched.delete(operation.id);
    };
  }

  private async greet(watched: Watched, watcher: Watcher): Promise<void> {
    const { last } = watched;
    if (!this.cache) await Promise.resolve();
    const cached = this.cache ? await this.cached(watched.operation, true) : null;
    if (!watched.watchers.has(watcher)) return;
    if (cached) watcher.next(cached, DataSource.cache);
    else if (last && last.user === this.user) watcher.next(last.response, last.source);
  }

  private listen(watched: Watched): void {
    const { operation } = watched;
    watched.stop = this.stream.subscribe(operation, {
      next: (response) => {
        watched.retried = false;
        void this.publish(operation, response, DataSource.server);
      },
      error: (error) => {
        watched.stop = null;
        void this.lost(watched, error);
      },
    });
  }

  private async lost(watched: Watched, error: FirebaseError): Promise<void> {
    if (isUnauthorized(error) && !watched.retried) {
      watched.retried = true;
      if ((await this.hasNewToken(await this.token())) && watched.watchers.size > 0) {
        this.listen(watched);
        return;
      }
    }
    for (const watcher of [...watched.watchers]) watcher.error(error);
  }

  private async request(operation: Operation, isMutation: boolean, signal: AbortSignal): Promise<ServerResponse> {
    const endpoint = isMutation ? "executeMutation" : "executeQuery";
    const { name, variables } = operation;
    const { status, text } = await requestText(`${this.baseUrl()}/v1/${this.connector()}:${endpoint}`, {
      method: "POST",
      headers: { ...(await this.headers()), "Content-Type": "application/json", Accept: "application/json" },
      body: JSON.stringify({ name: this.connector(), operationName: name, variables }),
      signal,
    });
    let body: unknown = null;
    try {
      body = JSON.parse(text);
    } catch {
    }
    if (status !== 200) throw serverError(status, body);
    if (body === null || typeof body !== "object") {
      throw new DataConnectError(DataConnectErrorCode.other, "the server's answer is not a JSON object");
    }
    return serverResponse(body);
  }

  private newStream(): ConnectorStream {
    const { location, service } = this.config;
    return new ConnectorStream({
      url: () =>
        `${this.baseUrl().replace(/^http/, "ws")}/ws/${STREAM_SERVICE}/${this.app.options.projectId}/locations/${location}/services/${service}`,
      connector: () => this.connector(),
      headers: () => this.headers(),
      open: this.settings.openSocket ?? connectSocket,
    });
  }

  private baseUrl(): string {
    const emulator = this.emulator;
    if (!emulator) return this.app.serviceUrl("dataConnect");
    const { host, port } = emulator.options.dataConnect ?? {};
    return `${emulator.isSecure ? "https" : "http"}://${host}:${port}`;
  }

  private connector(): string {
    const { connector, location, service } = this.config;
    return `projects/${this.app.options.projectId}/locations/${location}/services/${service}/connectors/${connector}`;
  }

  private async headers(): Promise<Record<string, string>> {
    const token = await this.token();
    const headers = await this.app.requestHeaders();
    if (headers["X-Goog-Api-Client"] && this.settings.sdkType === CallerSDKType.generated) {
      headers["X-Goog-Api-Client"] += " nsh/gen";
    }
    if (token) headers["X-Firebase-Auth-Token"] = token;
    return {
      ...headers,
      "X-Firebase-GMPID": this.app.options.appId,
      "X-Firebase-Client": `nsh-fire-dc/${SDK_VERSION}`,
      "X-Client-Version": `nsh/${SDK_VERSION}`,
    };
  }

  private async token(): Promise<string | null> {
    try {
      const token = await this.app.authToken();
      this.setUser(userOf(token));
      return token;
    } catch (error) {
      this.app.assertActive();
      log("warn", "data-connect", `no ID token: ${toFirebaseError(error).code}`);
      return null;
    }
  }

  private async hasNewToken(used: string | null): Promise<boolean> {
    const fresh = await this.app.authToken(true).catch(() => null);
    return fresh !== null && fresh !== used;
  }

  private setUser(user: string | null): boolean {
    if (user === this.user) return false;
    this.user = user;
    for (const watched of this.watched.values()) watched.last = null;
    this.stream.reconnect();
    return true;
  }

  private cacheKey(operation: Operation): string {
    return `${this.baseUrl()} ${operation.id}`;
  }
}

export abstract class OperationRef<Data, Variables> {
  readonly operation: Operation;
  private readonly deserializer: Deserializer<Data> | undefined;

  constructor(
    readonly dataConnect: FirebaseDataConnect,
    readonly operationName: string,
    readonly variables: Variables | null | undefined,
    settings: OperationSettings<Data, Variables> = {},
  ) {
    let encoded: unknown;
    try {
      encoded = toVariables(variables, settings.serializer);
    } catch (error) {
      throw codecError(error, "the variables could not be encoded");
    }
    const id = encoded === undefined ? operationName : `${operationName}::${canonicalJson(encoded)}`;
    this.operation = { id, name: operationName, variables: encoded };
    this.deserializer = settings.deserializer;
  }

  protected decode({ data, errors }: ServerResponse): Data {
    const read = () => (this.deserializer ? this.deserializer(JSON.stringify(data)) : (data as Data));
    if (errors.length > 0) {
      let partial: Data | null = null;
      try {
        partial = read();
      } catch {
      }
      throw new DataConnectOperationError({ errors: errors.map(errorInfo), rawData: data, data: partial });
    }
    try {
      return read();
    } catch (error) {
      throw codecError(error, "the data could not be decoded");
    }
  }
}

export class QueryRef<Data = unknown, Variables = unknown> extends OperationRef<Data, Variables> {
  async execute(options: QueryOptions = {}): Promise<QueryResult<Data, Variables>> {
    const { fetchPolicy = QueryFetchPolicy.preferCache } = options;
    if (fetchPolicy !== QueryFetchPolicy.serverOnly) {
      const isCacheOnly = fetchPolicy === QueryFetchPolicy.cacheOnly;
      const cached = await this.dataConnect.cached(this.operation, isCacheOnly);
      if (cached) return this.settle(cached, DataSource.cache);
      if (isCacheOnly) throw new DataConnectError(DataConnectErrorCode.cacheMiss, "the cache has no answer to the query");
    }
    return this.settle(await this.dataConnect.fetch(this.operation, false, options), DataSource.server);
  }

  subscribe(
    observer: QueryObserver<Data, Variables> | ((result: QueryResult<Data, Variables>) => void),
    onError?: (error: FirebaseError) => void,
  ): () => void {
    const next = typeof observer === "function" ? observer : (result: QueryResult<Data, Variables>) => observer.next(result);
    const error = typeof observer === "function" ? onError : (thrown: FirebaseError) => observer.error?.(thrown);
    const fail = (thrown: FirebaseError) => calling(() => error?.(thrown));
    return this.dataConnect.watch(this.operation, {
      error: fail,
      next: (response, source) => {
        let result: QueryResult<Data, Variables>;
        try {
          result = this.result(response, source);
        } catch (thrown) {
          fail(toFirebaseError(thrown));
          return;
        }
        calling(() => next(result));
      },
    });
  }

  private async settle(response: ServerResponse, source: DataSource): Promise<QueryResult<Data, Variables>> {
    const result = this.result(response, source);
    await this.dataConnect.publish(this.operation, response, source);
    return result;
  }

  private result(response: ServerResponse, source: DataSource): QueryResult<Data, Variables> {
    return { data: this.decode(response), source, ref: this, dataConnect: this.dataConnect };
  }
}

export class MutationRef<Data = unknown, Variables = unknown> extends OperationRef<Data, Variables> {
  async execute(options: CallOptions = {}): Promise<OperationResult<Data, Variables>> {
    const response = await this.dataConnect.fetch(this.operation, true, options);
    return { data: this.decode(response), source: DataSource.server, ref: this, dataConnect: this.dataConnect };
  }
}

function calling(callback: () => void): void {
  try {
    callback();
  } catch {
    log("error", "data-connect", "a query listener threw");
  }
}

function userOf(token: string | null): string | null {
  if (token === null) return null;
  try {
    const payload = (token.split(".")[1] ?? "").replace(/-/g, "+").replace(/_/g, "/");
    const claims = JSON.parse(atob(payload)) as { user_id?: unknown; sub?: unknown };
    const user = claims.user_id ?? claims.sub;
    return typeof user === "string" ? user : UNREADABLE_USER;
  } catch {
    return UNREADABLE_USER;
  }
}

const instances = new WeakMap<FirebaseApp, Map<string, FirebaseDataConnect>>();

export function getDataConnect(
  config: ConnectorConfig,
  app: FirebaseApp = getApp(),
  settings?: DataConnectSettings,
): FirebaseDataConnect {
  const key = JSON.stringify([config.location, config.service, config.connector]);
  const known = instances.get(app) ?? new Map<string, FirebaseDataConnect>();
  instances.set(app, known);
  const dataConnect = known.get(key) ?? new FirebaseDataConnect(app, { ...config }, settings);
  known.set(key, dataConnect);
  return dataConnect;
}

export function connectDataConnectEmulator(
  dataConnect: FirebaseDataConnect,
  host: string,
  port: number,
  settings?: EmulatorSettings,
): void {
  dataConnect.useDataConnectEmulator(host, port, settings);
}
