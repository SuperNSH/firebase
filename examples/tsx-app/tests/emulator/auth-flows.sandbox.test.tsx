import { describe, expect, open, test } from "nsh/test";

async function run(scenario: string): Promise<unknown> {
  const app = await open("../auth-flows-app.tsx", { network: "live", storage: { scenario } });
  await app.waitUntil(() => app.texts().some((text) => /^(done|failed) /.test(text)), { timeout: 25_000 });
  const text = app.texts().find((shown) => /^(done|failed) /.test(shown)) as string;
  if (text.startsWith("failed ")) throw new Error(text);
  return JSON.parse(text.slice("done ".length));
}

const expected: Record<string, unknown> = {
  profile: {
    isNewUser: true,
    operationType: "signIn",
    before: { displayName: null, emailVerified: false },
    named: ["Ada", "https://demo-nsh.test/a.png", "Ada"],
    cleared: null,
    providers: ["password"],
    created: "string",
    provider: "password",
    sub: true,
    methods: ["password"],
    token: "string",
  },
  emailActions: {
    operation: "VERIFY_EMAIL",
    sameEmail: true,
    emailVerified: true,
    reused: "auth/invalid-action-code",
    resetEmail: true,
    old: "auth/wrong-password",
    change: ["VERIFY_AND_CHANGE_EMAIL", true, true],
    moved: true,
  },
  emailLink: { isLink: true, isNewUser: true, email: true, emailVerified: true, notALink: false },
  federated: {
    providerId: "google.com",
    isNewUser: [true, false],
    profileName: "Flow User",
    displayName: "Flow User",
    sameUser: true,
    fromResult: "google.com",
    taken: "auth/credential-already-in-use",
    carried: true,
  },
  linking: {
    sameAnonymous: true,
    operationType: "link",
    sameUser: true,
    isAnonymous: false,
    twice: "auth/provider-already-linked",
    providers: ["google.com", "password"],
    left: ["password"],
    absent: "auth/no-such-provider",
    mismatch: "auth/user-mismatch",
    afterDelete: null,
    gone: "auth/user-not-found",
  },
  phone: {
    wrong: "auth/invalid-verification-code",
    providerId: "phone",
    phone: true,
    moved: true,
    state: "sent",
    taken: "auth/credential-already-in-use",
    invalid: "auth/invalid-phone-number",
    empty: "auth/missing-phone-number",
  },
  multiFactor: {
    enrolled: [["phone", "work phone"]],
    needed: "auth/multi-factor-auth-required",
    hint: "work phone",
    wrong: "auth/invalid-verification-code",
    second: "phone",
    left: 0,
    plain: true,
  },
  tenants: { tenantId: "tenant-a", displayName: "Tenant", mismatch: "auth/tenant-id-mismatch" },
  customToken: { uid: true, anonymous: false, provider: null, role: "x" },
  observers: [
    "state:out",
    "token:out",
    "user:out",
    "state:in",
    "token:in",
    "user:null",
    "user:Ada",
    "state:out",
    "token:out",
    "user:out",
  ],
};

describe("auth flows on the emulator", () => {
  for (const [scenario, result] of Object.entries(expected)) {
    test(scenario, async () => {
      expect(await run(scenario)).toEqual(result);
    });
  }
});
