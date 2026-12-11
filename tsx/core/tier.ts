import { host } from "nsh";
import { CODES, FirebaseError, toFirebaseError } from "./error";
import { withDeadline, type CallOptions } from "./deadline";

export interface FirebaseTier {
  readonly kind: "native" | "pure";
  call(name: string, args?: unknown, options?: CallOptions): Promise<unknown>;
  post(name: string, args?: unknown): void;
  on(event: string, listener: (payload: unknown) => void): () => void;
}

export class NativeTier implements FirebaseTier {
  readonly kind = "native" as const;

  async call(name: string, args?: unknown, options?: CallOptions): Promise<unknown> {
    try {
      return await withDeadline(name, 0, options?.signal, () =>
        host.call(
          name,
          args ?? null,
          options?.timeoutMs === undefined ? undefined : { timeout: options.timeoutMs },
        ),
      );
    } catch (error) {
      throw toFirebaseError(error);
    }
  }

  post(name: string, args?: unknown): void {
    try {
      host.post(name, args ?? null);
    } catch (error) {
      throw toFirebaseError(error);
    }
  }

  on(event: string, listener: (payload: unknown) => void): () => void {
    return host.on(event, listener);
  }
}

export class PureTier implements FirebaseTier {
  readonly kind = "pure" as const;

  call(name: string): Promise<never> {
    return Promise.reject(unavailable(name));
  }

  post(name: string): void {
    throw unavailable(name);
  }

  on(): () => void {
    return () => {};
  }
}

function unavailable(name: string): FirebaseError {
  return new FirebaseError(
    CODES.unavailable,
    `no host answers \`${name}\` in the pure tier; use the product's fetch transport`,
    "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM",
  );
}

export function createTier(): FirebaseTier {
  return host.available() ? new NativeTier() : new PureTier();
}
