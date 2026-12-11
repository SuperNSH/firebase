import type { AuthCredential } from "./credentials";
import type { MultiFactorResolver } from "./mfa";

const credentials = new WeakMap<object, AuthCredential>();
const resolvers = new WeakMap<object, MultiFactorResolver>();

export function attachCredential<E extends object>(error: E, credential: AuthCredential | null): E {
  if (credential !== null) credentials.set(error, credential);
  return error;
}

export function attachResolver<E extends object>(error: E, resolver: MultiFactorResolver): E {
  resolvers.set(error, resolver);
  return error;
}

export function credentialOf(error: unknown): AuthCredential | null {
  return typeof error === "object" && error !== null ? (credentials.get(error) ?? null) : null;
}

export function resolverOf(error: unknown): MultiFactorResolver | null {
  return typeof error === "object" && error !== null ? (resolvers.get(error) ?? null) : null;
}
