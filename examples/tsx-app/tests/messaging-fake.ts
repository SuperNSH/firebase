import { useNative } from "nsh-firebase/core";
import { CALL_VECTORS, EVENT_VECTORS } from "./contract/runner.vectors.gen";

export interface FakeNative {
  calls: { name: string; args: unknown }[];
  replies: Record<string, unknown>;
  emit(event: string, payload: unknown): void;
}

export function fakeNative(products: string[]): FakeNative {
  let heard: (event: string, json: string) => void = () => {};
  const fake: FakeNative = {
    calls: [],
    replies: {},
    emit: (event, payload) => heard(event, JSON.stringify(payload)),
  };
  useNative({
    available: () => true,
    capabilities: () =>
      JSON.stringify({ protocol: 2, platform: "ios", sdkVersion: "0", products, features: [], configured: true }),
    call: (name, json) => {
      if (!name.startsWith("firebase.core.")) fake.calls.push({ name, args: JSON.parse(json) });
      return Promise.resolve(JSON.stringify(fake.replies[name] ?? CALL_VECTORS[name].replies[0]));
    },
    listen: (listener) => {
      heard = listener;
      return () => {};
    },
  });
  return fake;
}

export function eventPayloads(name: string): Record<string, unknown>[] {
  return EVENT_VECTORS[name].payloads;
}

export function callReplies(name: string): Record<string, unknown>[] {
  return CALL_VECTORS[name].replies;
}

export async function settle(): Promise<void> {
  for (let turn = 0; turn < 60; turn += 1) await Promise.resolve();
}

export async function codeOf(work: () => unknown): Promise<string> {
  try {
    await work();
    return "answered";
  } catch (error) {
    return (error as { code?: string }).code ?? String(error);
  }
}

export async function runScenarios(scenarios: Record<string, () => Promise<unknown>>): Promise<string> {
  const results: Record<string, unknown> = {};
  for (const [name, scenario] of Object.entries(scenarios)) {
    const result = await scenario().catch((error) => `threw ${error}`);
    results[name] = JSON.parse(JSON.stringify(result));
  }
  return JSON.stringify(results);
}
