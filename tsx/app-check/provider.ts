import { platform } from "nsh";
import type { WireCalls } from "../core";
import { invalidArgument } from "./error";

type WireProvider = WireCalls["firebase.appCheck.activate"]["args"]["provider"];

export interface CustomProviderToken {
  token: string;
  expireTimeMillis: number;
}

export interface CustomProviderOptions {
  getToken(request: { limitedUse: boolean }): Promise<CustomProviderToken>;
}

export class CustomProvider {
  private readonly options: CustomProviderOptions;

  constructor(options: CustomProviderOptions) {
    if (typeof options?.getToken !== "function") throw invalidArgument("CustomProvider needs a getToken function");
    this.options = options;
  }

  async getToken(request = { limitedUse: false }): Promise<CustomProviderToken> {
    return this.options.getToken(request);
  }
}

export class DebugProvider {
  constructor(readonly debugToken?: string) {}
}

export type Attestation = "appAttest" | "deviceCheck" | "appAttestWithDeviceCheckFallback" | "playIntegrity";

export class NativeProvider {
  constructor(readonly attestation: Attestation) {}
}

export class ReCaptchaV3Provider {
  readonly enterprise = false;

  constructor(readonly siteKey: string) {}
}

export class ReCaptchaEnterpriseProvider {
  readonly enterprise = true;

  constructor(readonly siteKey: string) {}
}

interface DebugChoice {
  provider: "debug";
  debugToken?: string;
}

interface NativeChoice<P> {
  provider?: P | "debug" | "recaptcha" | "recaptchaEnterprise";
  debugToken?: string;
  siteKey?: string;
}

export interface PlatformProviderOptions {
  apple?: NativeChoice<"appAttest" | "deviceCheck" | "appAttestWithDeviceCheckFallback">;
  android?: NativeChoice<"playIntegrity">;
  web?: { provider?: "debug" | "reCaptchaV3" | "reCaptchaEnterprise"; debugToken?: string; siteKey?: string };
  windows?: DebugChoice;
  linux?: DebugChoice;
}

export class PlatformProvider {
  constructor(public providerOptions: PlatformProviderOptions = {}) {}

  configure(options: PlatformProviderOptions): void {
    this.providerOptions = options;
  }
}

export type AppCheckProvider =
  | CustomProvider
  | CustomProviderOptions
  | DebugProvider
  | NativeProvider
  | ReCaptchaV3Provider
  | ReCaptchaEnterpriseProvider
  | PlatformProvider
  | { providerOptions: PlatformProviderOptions };

export type Source =
  | { kind: "custom"; getToken: CustomProviderOptions["getToken"] }
  | { kind: "debug"; debugToken: string }
  | { kind: "native"; provider: WireProvider }
  | { kind: "recaptcha"; siteKey: string; enterprise: boolean }
  | { kind: "none" };

interface Choice {
  provider?: string;
  debugToken?: string;
  siteKey?: string;
}

const DEFAULTS: Record<string, string> = { apple: "deviceCheck", android: "playIntegrity", web: "reCaptchaV3" };
const CHOICES: Record<string, string[]> = {
  apple: ["debug", "deviceCheck", "appAttest", "appAttestWithDeviceCheckFallback", "recaptcha", "recaptchaEnterprise"],
  android: ["debug", "playIntegrity", "recaptcha", "recaptchaEnterprise"],
  web: ["debug", "reCaptchaV3", "reCaptchaEnterprise"],
  windows: ["debug"],
  linux: ["debug"],
};

export function sourceOf(provider: AppCheckProvider | undefined): Source {
  if (typeof provider !== "object" || provider === null) throw invalidArgument("App Check needs a provider");
  if (provider instanceof DebugProvider) return { kind: "debug", debugToken: provider.debugToken ?? "" };
  if (provider instanceof NativeProvider) return { kind: "native", provider: provider.attestation };
  if (provider instanceof ReCaptchaV3Provider || provider instanceof ReCaptchaEnterpriseProvider) {
    return recaptcha(provider.siteKey, provider.enterprise);
  }
  if ("providerOptions" in provider) return platformSource(provider.providerOptions);
  if (typeof provider.getToken === "function") {
    return { kind: "custom", getToken: (request) => provider.getToken(request) };
  }
  throw invalidArgument("App Check needs a provider");
}

function platformSource(options: PlatformProviderOptions): Source {
  const name = platform.os === "ios" || platform.os === "macos" ? "apple" : platform.os;
  const choice = (options as Record<string, Choice | undefined> | undefined)?.[name];
  if (!choice) return { kind: "none" };
  const provider = choice.provider ?? DEFAULTS[name] ?? "debug";
  if (!CHOICES[name]?.includes(provider)) throw invalidArgument(`${provider} is not an App Check provider for ${name}`);
  if (provider === "debug") return { kind: "debug", debugToken: choice.debugToken ?? "" };
  if (/^recaptcha/i.test(provider)) return recaptcha(choice.siteKey, provider.endsWith("Enterprise"));
  return { kind: "native", provider: provider as Attestation };
}

function recaptcha(siteKey: string | undefined, enterprise: boolean): Source {
  if (!siteKey) throw invalidArgument("a reCAPTCHA provider needs a site key");
  return { kind: "recaptcha", siteKey, enterprise };
}
