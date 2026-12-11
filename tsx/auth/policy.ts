import type { Auth } from "./auth";
import { textOf, type Reply } from "./wire";

const SERVER_MINIMUM_LENGTH = 6;

export interface PasswordPolicy {
  readonly customStrengthOptions: {
    readonly minPasswordLength?: number;
    readonly maxPasswordLength?: number;
    readonly containsLowercaseLetter?: boolean;
    readonly containsUppercaseLetter?: boolean;
    readonly containsNumericCharacter?: boolean;
    readonly containsNonAlphanumericCharacter?: boolean;
  };
  readonly allowedNonAlphanumericCharacters: string;
  readonly enforcementState: string;
  readonly forceUpgradeOnSignin: boolean;
}

export interface PasswordValidationStatus {
  readonly isValid: boolean;
  readonly meetsMinPasswordLength?: boolean;
  readonly meetsMaxPasswordLength?: boolean;
  readonly containsLowercaseLetter?: boolean;
  readonly containsUppercaseLetter?: boolean;
  readonly containsNumericCharacter?: boolean;
  readonly containsNonAlphanumericCharacter?: boolean;
  readonly passwordPolicy: PasswordPolicy;
}

function dropAbsent<T extends object>(fields: T): T {
  return Object.fromEntries(Object.entries(fields).filter(([, value]) => value !== undefined)) as T;
}

export function passwordPolicyOf(reply: Reply): PasswordPolicy {
  const options = (typeof reply.customStrengthOptions === "object" ? (reply.customStrengthOptions ?? {}) : {}) as Reply;
  const number = (name: string) => (typeof options[name] === "number" ? (options[name] as number) : undefined);
  const flag = (name: string) => (typeof options[name] === "boolean" ? (options[name] as boolean) : undefined);
  const allowed = reply.allowedNonAlphanumericCharacters;
  const state = textOf(reply, "enforcementState") ?? "OFF";
  return {
    customStrengthOptions: dropAbsent({
      minPasswordLength: number("minPasswordLength") ?? SERVER_MINIMUM_LENGTH,
      maxPasswordLength: number("maxPasswordLength"),
      containsLowercaseLetter: flag("containsLowercaseCharacter"),
      containsUppercaseLetter: flag("containsUppercaseCharacter"),
      containsNumericCharacter: flag("containsNumericCharacter"),
      containsNonAlphanumericCharacter: flag("containsNonAlphanumericCharacter"),
    }),
    allowedNonAlphanumericCharacters: Array.isArray(allowed) ? allowed.join("") : "",
    enforcementState: state === "ENFORCEMENT_STATE_UNSPECIFIED" ? "OFF" : state,
    forceUpgradeOnSignin: reply.forceUpgradeOnSignin === true,
  };
}

export function checkPassword(policy: PasswordPolicy, password: string): PasswordValidationStatus {
  const rules = policy.customStrengthOptions;
  const has = (required: boolean | undefined, test: (char: string) => boolean) =>
    required ? [...password].some(test) : undefined;
  const checks = dropAbsent({
    meetsMinPasswordLength:
      rules.minPasswordLength === undefined ? undefined : password.length >= rules.minPasswordLength,
    meetsMaxPasswordLength:
      rules.maxPasswordLength === undefined ? undefined : password.length <= rules.maxPasswordLength,
    containsLowercaseLetter: has(rules.containsLowercaseLetter, (char) => char >= "a" && char <= "z"),
    containsUppercaseLetter: has(rules.containsUppercaseLetter, (char) => char >= "A" && char <= "Z"),
    containsNumericCharacter: has(rules.containsNumericCharacter, (char) => char >= "0" && char <= "9"),
    containsNonAlphanumericCharacter: has(rules.containsNonAlphanumericCharacter, (char) =>
      policy.allowedNonAlphanumericCharacters.includes(char),
    ),
  });
  return { isValid: !Object.values(checks).includes(false), ...checks, passwordPolicy: policy };
}

export async function validatePassword(auth: Auth, password: string): Promise<PasswordValidationStatus> {
  return checkPassword(passwordPolicyOf(await auth.get("passwordPolicy", {}, "v2")), password);
}
