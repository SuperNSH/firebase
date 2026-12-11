import type { EmulatorMockTokenOptions } from "./types";
import { Bytes } from "./values";
import { invalidArgument } from "./wire";

function base64Url(value: unknown): string {
  const base64 = Bytes.fromUint8Array(new TextEncoder().encode(JSON.stringify(value))).toBase64();
  return base64.replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function mockUserToken(claims: EmulatorMockTokenOptions, projectId: string): string {
  const user = claims.sub ?? claims.user_id;
  if (!user) throw invalidArgument("mockUserToken needs a sub or a user_id");
  if ("uid" in claims) throw invalidArgument("mockUserToken takes sub in place of uid");
  const now = Number(claims.iat ?? 0);
  const payload = {
    iss: `https://securetoken.google.com/${projectId}`,
    aud: projectId,
    iat: now,
    exp: now + 3600,
    auth_time: now,
    sub: user,
    user_id: user,
    firebase: { sign_in_provider: "custom", identities: {} },
    ...claims,
  };
  return `${base64Url({ alg: "none", type: "JWT" })}.${base64Url(payload)}.`;
}
