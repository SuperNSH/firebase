import { FirebaseNative } from "nsh-firebase-native";
import type { WireCalls } from "nsh-firebase/core";

export type Outcome = { value: unknown } | { code: string };

type CallsOf<Product extends string> = Extract<keyof WireCalls, `firebase.${Product}.${string}`>;

export const interactive = Symbol("interactive");

export type Probe<Product extends string> = {
  [Name in CallsOf<Product>]: WireCalls[Name]["args"] | typeof interactive;
};

export async function outcome(work: () => Promise<unknown>): Promise<Outcome> {
  try {
    return { value: await work() };
  } catch (error) {
    return { code: (error as { code?: string }).code ?? String(error) };
  }
}

export function ask<Name extends keyof WireCalls>(name: Name, args: WireCalls[Name]["args"]): Promise<Outcome> {
  return outcome(async () => JSON.parse(await FirebaseNative.call(name, JSON.stringify(args))));
}

export async function askAll<Product extends string>(probe: Probe<Product>): Promise<Record<string, Outcome>> {
  const calls = Object.entries(probe).filter(([, args]) => args !== interactive);
  const outcomes = calls.map(async ([name, args]) => [name, await ask(name as keyof WireCalls, args as never)]);
  return Object.fromEntries(await Promise.all(outcomes));
}
