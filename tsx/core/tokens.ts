import { withDeadline } from "./deadline";

const TOKEN_TIMEOUT_MS = 30_000;

export interface AppCheckTokenRequest {
  forceRefresh?: boolean;
  limitedUse?: boolean;
}

export type AuthTokenProvider = (forceRefresh: boolean) => Promise<string | null>;
export type AppCheckTokenProvider = (request: AppCheckTokenRequest) => Promise<string | null>;
export type AuthTokenListener = (token: string | null) => void;

interface Flight {
  forced: boolean;
  token: Promise<string | null>;
}

function bounded(fetch: () => Promise<string | null>): Promise<string | null> {
  return withDeadline("the token provider", TOKEN_TIMEOUT_MS, undefined, () => Promise.resolve().then(fetch));
}

class SharedToken {
  private flight: Flight | null = null;

  get(forced: boolean, fetch: () => Promise<string | null>): Promise<string | null> {
    if (this.flight && (this.flight.forced || !forced)) return this.flight.token;
    const flight: Flight = { forced, token: bounded(fetch) };
    this.flight = flight;
    const land = () => {
      if (this.flight === flight) this.flight = null;
    };
    flight.token.then(land, land);
    return flight.token;
  }

  clear(): void {
    this.flight = null;
  }
}

export class TokenHub {
  private authProvider: AuthTokenProvider | null = null;
  private appCheckProvider: AppCheckTokenProvider | null = null;
  private readonly auth = new SharedToken();
  private readonly appCheck = new SharedToken();
  private readonly listeners = new Set<AuthTokenListener>();
  private announced: string | null | undefined;

  setAuthProvider(provider: AuthTokenProvider | null): void {
    this.authProvider = provider;
    this.announced = undefined;
    this.auth.clear();
  }

  setAppCheckProvider(provider: AppCheckTokenProvider | null): void {
    this.appCheckProvider = provider;
    this.appCheck.clear();
  }

  authToken(forceRefresh: boolean): Promise<string | null> {
    const provider = this.authProvider;
    if (!provider) return Promise.resolve(null);
    return this.auth.get(forceRefresh, () => provider(forceRefresh));
  }

  async appCheckToken(request: AppCheckTokenRequest): Promise<string | null> {
    const provider = this.appCheckProvider;
    if (!provider) return null;
    if (request.limitedUse) return bounded(() => provider(request));
    return this.appCheck.get(request.forceRefresh === true, () => provider(request));
  }

  onAuthTokenChanged(listener: AuthTokenListener): () => void {
    const own: AuthTokenListener = (token) => listener(token);
    this.listeners.add(own);
    return () => {
      this.listeners.delete(own);
    };
  }

  announcedToken(): string | null | undefined {
    return this.announced;
  }

  authTokenChanged(token: string | null): void {
    this.announced = token;
    this.auth.clear();
    for (const listener of [...this.listeners]) listener(token);
  }

  dispose(): void {
    this.setAuthProvider(null);
    this.setAppCheckProvider(null);
    this.listeners.clear();
  }
}
