import { cleanup, platform, signal, WebView } from "nsh";

import { CODES, FirebaseError, withDeadline } from "../core";
import type { Auth } from "./auth";
import { authError } from "./error";
import type { ApplicationVerifier } from "./phone";
import { recaptcha } from "./web";
import { parseReply, textOf } from "./wire";

const CHALLENGE_TIMEOUT_MS = 120_000;

export interface RecaptchaOptions {
  verifierUrl?: string;
  timeoutMs?: number;
  signal?: AbortSignal;
}

export interface RecaptchaChallenge {
  src?: string;
  html?: string;
  baseUrl?: string;
}

interface Waiting {
  resolve: (token: string) => void;
  reject: (error: FirebaseError) => void;
}

export function challengePage(siteKey: string): string {
  const key = JSON.stringify(siteKey).replace(/</g, "\\u003c");
  return `<!doctype html><html><head><meta name="viewport" content="width=device-width">
<style>body{margin:0;display:flex;justify-content:center;align-items:center;min-height:100vh}</style>
<script>
const post = (message) => window.nsh.postMessage(JSON.stringify(message));
function ready() {
  grecaptcha.render("challenge", {
    sitekey: ${key},
    callback: (token) => post({ type: "token", token }),
    "expired-callback": () => post({ type: "expired" }),
    "error-callback": () => post({ type: "error" }),
  });
}
</script>
<script src="https://www.google.com/recaptcha/api.js?onload=ready&render=explicit" onerror="post({ type: 'error' })" async></script>
</head><body><div id="challenge"></div></body></html>`;
}

export class RecaptchaVerifier implements ApplicationVerifier {
  readonly type = "recaptcha";
  readonly challenge = signal<RecaptchaChallenge | null>(null);
  private views = 0;
  private waiting: Waiting | null = null;

  constructor(
    private readonly auth: Auth,
    private readonly options: RecaptchaOptions = {},
  ) {}

  async verify(): Promise<string> {
    const { timeoutMs = CHALLENGE_TIMEOUT_MS, signal: abort } = this.options;
    if (platform.os === "web") {
      const siteKey = await this.siteKey();
      return (await recaptcha({ siteKey }, { timeoutMs, signal: abort })).token;
    }
    const challenge = await this.challengeFor();
    if (this.views === 0) {
      throw authError("invalidArgument", "show a RecaptchaView for this verifier before using it");
    }
    let waiting: Waiting | null = null;
    try {
      return await withDeadline("the reCAPTCHA", timeoutMs, abort, () =>
        new Promise<string>((resolve, reject) => {
          this.cancel();
          waiting = { resolve, reject };
          this.waiting = waiting;
          this.challenge.set(challenge);
        }),
      );
    } finally {
      if (this.waiting === waiting) this.close();
    }
  }

  cancel(): void {
    const { waiting } = this;
    this.close();
    waiting?.reject(new FirebaseError(CODES.cancelled, "the reCAPTCHA was cancelled"));
  }

  receive(data: string): void {
    let token: string | null = null;
    try {
      const message = parseReply(data);
      const type = textOf(message, "type");
      if (type !== "token" && type !== "expired" && type !== "error") return;
      token = type === "token" ? textOf(message, "token") : null;
    } catch {
      return;
    }
    if (token === null) this.fail(authError("captchaCheckFailed", "the reCAPTCHA was not solved"));
    else this.waiting?.resolve(token);
  }

  pageFailed(code: string | undefined): void {
    this.fail(
      code === "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM"
        ? new FirebaseError(CODES.unavailable, "this device shows no web view")
        : authError("captchaCheckFailed", "the reCAPTCHA page did not load"),
    );
  }

  shown(): () => void {
    this.views += 1;
    return () => {
      this.views -= 1;
      if (this.views === 0) this.cancel();
    };
  }

  private fail(error: FirebaseError): void {
    this.waiting?.reject(error);
  }

  private close(): void {
    this.waiting = null;
    this.challenge.set(null);
  }

  private async siteKey(): Promise<string> {
    const siteKey = textOf(await this.auth.get("recaptchaParams"), "recaptchaSiteKey");
    if (siteKey === null) throw authError("invalidResponse", "the reply has no usable recaptchaSiteKey");
    return siteKey;
  }

  private async challengeFor(): Promise<RecaptchaChallenge> {
    if (this.options.verifierUrl) return { src: this.options.verifierUrl };
    if (platform.os === "windows") {
      throw new FirebaseError(CODES.unavailable, "a reCAPTCHA on Windows needs the verifierUrl of an https page");
    }
    const domain = this.auth.customAuthDomain;
    if (domain === null) throw authError("authDomainConfigRequired", "a reCAPTCHA needs authDomain in the app options");
    return { html: challengePage(await this.siteKey()), baseUrl: `https://${domain}/` };
  }
}

export function RecaptchaView(props: { verifier: RecaptchaVerifier; class?: string }) {
  cleanup(props.verifier.shown());
  return (
    <If when={props.verifier.challenge()}>
      {(challenge) => (
        <WebView
          {...challenge()}
          class={props.class ?? "flex-1"}
          onMessage={(event) => props.verifier.receive(event.data)}
          onError={(event) => props.verifier.pageFailed(event.code)}
        />
      )}
    </If>
  );
}
