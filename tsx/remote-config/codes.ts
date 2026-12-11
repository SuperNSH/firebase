import { WIRE_CODES } from "../core";

export const RC_CODES = {
  ...WIRE_CODES.remoteConfig,
  unavailable: "remote-config/unavailable",
  invalidTemplate: "remote-config/invalid-template",
} as const;
