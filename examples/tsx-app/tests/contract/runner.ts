import { describe, expect, open, test } from "nsh/test";
import type { ContractResult } from "./runner.app";
import { CALL_VECTORS } from "./runner.vectors.gen";

type Platform = "ios" | "android";

export async function contractResults(entry: string, options: { platform?: Platform } = {}): Promise<ContractResult[]> {
  const app = await open(entry, { clock: {}, ...options });
  await app.waitUntil(() => !app.texts().includes("running"));
  return JSON.parse(app.texts().join("")) as ContractResult[];
}

export function mapsItsFailure(result: ContractResult): boolean {
  return result.fireAndForget || result.code === null || result.code === CALL_VECTORS[result.name].errors[0].code;
}

export function contractSuite(
  product: string,
  entry: string,
  options: { platform?: Platform; excluded?: string[] } = {},
): void {
  const { excluded = [], ...openOptions } = options;
  describe(`the ${product} contract`, () => {
    test("every call emits its vector and maps its error", async () => {
      const results = await contractResults(entry, openOptions);
      const called = results.map((result) => result.name);
      const expected = Object.keys(CALL_VECTORS).filter(
        (name) => name.split(".")[1] === product && !excluded.includes(name),
      );
      expect(expected.filter((name) => !called.includes(name))).toEqual([]);
      for (const result of results) {
        const vector = CALL_VECTORS[result.name];
        expect({ name: result.name, args: result.emitted }).toEqual({
          name: result.name,
          args: vector.args[result.vector],
        });
      }
      const unmapped = results.filter((result) => !mapsItsFailure(result));
      expect(unmapped.map((result) => `${result.name} ${result.code}`)).toEqual([]);
    });
  });
}
