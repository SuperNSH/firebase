import { mount, signal, Text } from "nsh";
import { type FirebaseNativeModule, FirebaseError, useNative } from "nsh-firebase/core";
import { CALL_VECTORS } from "./runner.vectors.gen";

export interface ContractCase {
  name: string;
  run: () => Promise<unknown>;
  vector?: number;
  fireAndForget?: boolean;
}

export interface ContractResult {
  name: string;
  emitted: unknown;
  vector: number;
  code: string | null;
  fireAndForget: boolean;
}

export function vectorArgs<T>(name: string, index = 0): T {
  return CALL_VECTORS[name].args[index] as T;
}

function contractModule(products: string[], features: string[]) {
  let failing = false;
  let emitted: { name: string; args: unknown }[] = [];
  const module: FirebaseNativeModule = {
    available: () => true,
    capabilities: () => JSON.stringify({ protocol: 2, platform: "ios", sdkVersion: "0", products, features, configured: true }),
    call: (name, json) => {
      emitted.push({ name, args: JSON.parse(json) });
      const vector = CALL_VECTORS[name];
      if (failing) return Promise.reject(new Error(`nshfb2:${JSON.stringify(vector.errors[0])}`));
      return Promise.resolve(JSON.stringify(vector.replies[0]));
    },
    listen: () => () => {},
  };
  return {
    module,
    fail: (value: boolean) => {
      failing = value;
      emitted = [];
    },
    last: (name: string) => emitted.filter((entry) => entry.name === name).at(-1)?.args ?? null,
  };
}

async function runCase(native: ReturnType<typeof contractModule>, test: ContractCase): Promise<ContractResult> {
  native.fail(false);
  await test.run();
  const emitted = native.last(test.name);
  let code: string | null = null;
  if (!test.fireAndForget) {
    native.fail(true);
    code = await test.run().then(
      () => null,
      (error) => (error instanceof FirebaseError ? error.code : String(error)),
    );
  }
  return { name: test.name, emitted, vector: test.vector ?? 0, code, fireAndForget: test.fireAndForget === true };
}

export function mountContract(cases: ContractCase[]): void {
  const line = signal("running");
  mount(() => <Text testID="contract">{line()}</Text>);
  const products = [...new Set(cases.map((test) => test.name.split(".")[1]))];
  const native = contractModule([...products, "messaging"], ["session", "secure-store", "phone-auth", "auth-ui", "files", "recaptcha"]);
  useNative(native.module);
  void (async () => {
    const results: ContractResult[] = [];
    for (const test of cases) results.push(await runCase(native, test));
    line.set(JSON.stringify(results));
  })().catch((error) => line.set(`stopped: ${error}`));
}
