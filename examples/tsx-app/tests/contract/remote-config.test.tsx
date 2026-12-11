import { describe, expect, test } from "nsh/test";
import { RemoteConfigValue } from "nsh-firebase/remote-config";
import values from "../../../../contract/engine-vectors/remote-config/values.json";
import { contractSuite } from "./runner";

contractSuite("remote-config", "./remote-config-app.tsx");

describe("remote config values", () => {
  for (const { value, boolean, number } of values) {
    test(`reads ${JSON.stringify(value)} as a boolean and a number`, () => {
      const read = new RemoteConfigValue(value, "remote");
      expect(read.asBoolean()).toBe(boolean);
      expect(read.asNumber()).toBe(number);
    });
  }
});
