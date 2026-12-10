import { describe, expect, open, test } from "nsh/test";
import type { ContractResult } from "./runner.app";
import { CALL_VECTORS } from "./runner.vectors.gen";

export function contractSuite(
  product: string,
  entry: string,
  options: { platform?: "ios" | "android"; excluded?: string[] } = {},
): void {
  const { excluded = [], ...openOptions } = options;
  describe(`the ${product} contract`, () => {
    test("every call emits its vector and maps its error", async () => {
      const app = await open(entry, { clock: {}, ...openOptions });
      await app.waitUntil(() => !app.texts().includes("running"));
      const results = JSON.parse(app.texts().join("")) as ContractResult[];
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
        if (result.code !== null) expect(`${result.name} ${result.code}`).toBe(`${result.name} ${vector.errors[0].code}`);
      }
    });
  });
}
