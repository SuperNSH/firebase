export const LIVE_PATH = "/live.json";
export const LIVE_BODY = 'event: put\ndata: {"path":"/","data":{"ok":true}}\n\n';

export const answers: Record<number, unknown> = {
  19099: { localId: "smoke-user", idToken: "smoke", refreshToken: "smoke", expiresIn: "3600" },
  19000: { ok: true },
  19199: { name: "smoke.bin", bucket: "demo-nsh.firebasestorage.app", size: "1" },
  18080: {
    name: "projects/demo-nsh/databases/(default)/documents/smoke/doc",
    fields: { ok: { booleanValue: true } },
  },
  15001: { result: { pong: true } },
  18743: {
    candidates: [{ content: { role: "model", parts: [{ text: "pong" }] }, finishReason: "STOP" }],
  },
  19399: { data: { pong: true } },
  18742: { token: "smoke-token", ttl: "3600s" },
};
