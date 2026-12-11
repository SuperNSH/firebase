import { describe, expect, open, test } from "nsh/test";
import type { App, StubRequest } from "nsh/test";
import { SDK_VERSION } from "nsh-firebase/core";

const ENTRY = "./installations-entry.tsx";

const T0 = 1_767_258_000_000;
const REGISTER_URL =
  "https://firebaseinstallations.googleapis.com/v1/projects/demo-nsh/installations";
const TOKEN_GLOB = `${REGISTER_URL}/*/authTokens:generate`;
const STORE_KEY = "nsh.firebase.installations.[DEFAULT]";
const EXPIRES_AT = T0 + 604_800_000;
const REFRESH_AT = EXPIRES_AT - 3_600_000;
const REFRESHED_EXPIRES_AT = REFRESH_AT + 604_800_000;

interface Route {
  status: number;
  body: unknown;
  error?: string;
}

function registerRoute(): (request: StubRequest) => Route {
  return (request: StubRequest): Route => {
    const fid = (JSON.parse(request.body ?? "{}") as { fid?: string }).fid ?? "";
    return {
      status: 200,
      body: {
        name: `projects/demo-nsh/installations/${fid}`,
        fid,
        refreshToken: "refresh-token-1",
        authToken: { token: "auth-token-1", expiresIn: "604800s" },
      },
    };
  };
}

function tokenRoute(token: string): (request: StubRequest) => Route {
  return (): Route => ({
    status: 200,
    body: { token, expiresIn: "604800s" },
  });
}

function routes(
  register: Route | ((request: StubRequest) => Route),
  generate?: (request: StubRequest) => Route,
): Record<string, Route | ((request: StubRequest) => Route)> {
  const table: Record<string, Route | ((request: StubRequest) => Route)> = {
    [`POST ${REGISTER_URL}`]: register,
  };
  if (generate) table[`POST ${TOKEN_GLOB}`] = generate;
  return table;
}

function header(request: StubRequest, name: string): string | undefined {
  const lower = name.toLowerCase();
  const found = Object.keys(request.headers).find((key) => key.toLowerCase() === lower);
  return found === undefined ? undefined : request.headers[found];
}

const STORED_FID = "c0123456789abcdef-_xyz";
const STORED_RECORD = JSON.stringify({ v: 1, fid: STORED_FID, refreshToken: "stored-refresh" });

describe("installations", () => {
  test("the pure tier registers an FID, persists the record, and serves the cached token until it is due", async () => {
    const app: App = await open(ENTRY, {
      clock: { time: T0 },
      network: routes(registerRoute(), tokenRoute("auth-token-2")),
    });
    await app.press("id:get-id");
    await app.waitFor("text:/^id: [cdef][A-Za-z0-9_-]{21}$/");

    const sent = app.requests();
    expect(sent.length).toBe(1);
    expect(sent[0].method).toBe("POST");
    expect(sent[0].url).toBe(REGISTER_URL);
    expect(header(sent[0], "x-goog-api-key")).toBe("demo-nsh-fake-api-key");
    expect(header(sent[0], "Content-Type")).toBe("application/json");
    expect(header(sent[0], "Accept")).toBe("application/json");
    const body = JSON.parse(sent[0].body ?? "{}") as Record<string, string>;
    const fid = body.fid;
    expect(fid).toMatch(/^[cdef][A-Za-z0-9_-]{21}$/);
    expect(body.authVersion).toBe("FIS_v2");
    expect(body.appId).toBe("1:000000000000:web:demo-nsh");
    expect(body.sdkVersion).toBe(`w:${SDK_VERSION}`);

    await app.press("id:reinstall");
    await app.waitFor(`text:restored: fid=${fid} refresh=refresh-token-1`);
    const stored = JSON.parse(app.storage()[STORE_KEY] ?? "{}") as Record<string, unknown>;
    expect(stored).toEqual({ v: 1, fid, refreshToken: "refresh-token-1" });

    await app.press("id:get-token");
    await app.waitFor("text:token: auth-token-1");
    expect(app.requests().length).toBe(1);
    await app.press("id:expires");
    await app.waitFor(`text:expires: ${EXPIRES_AT}`);

    await app.press("id:due");
    await app.waitFor("text:due: false");
    app.clock?.fastForward(604_800_000 - 3_600_000);
    await app.press("id:due");
    await app.waitFor("text:due: true");

    await app.press("id:get-token");
    await app.waitFor("text:token: auth-token-2");
    const generated = app.requests();
    expect(generated.length).toBe(2);
    expect(generated[1].url).toBe(`${REGISTER_URL}/${fid}/authTokens:generate`);
    expect(header(generated[1], "Authorization")).toBe("FIS_v2 refresh-token-1");
    expect(JSON.parse(generated[1].body ?? "{}")).toEqual({
      installation: { sdkVersion: `w:${SDK_VERSION}`, appId: "1:000000000000:web:demo-nsh" },
    });
    await app.press("id:expires");
    await app.waitFor(`text:expires: ${REFRESHED_EXPIRES_AT}`);
  });

  test("a force refresh on an unregistered installation registers first, then mints", async () => {
    const app: App = await open(ENTRY, {
      clock: { time: T0 },
      network: routes(registerRoute(), tokenRoute("auth-token-gen-1")),
    });
    await app.press("id:force");
    await app.waitFor("text:refresh: auth-token-gen-1");
    expect(app.requests().length).toBe(2);
    await app.press("id:get-token");
    await app.waitFor("text:token: auth-token-gen-1");
    expect(app.requests().length).toBe(2);
  });

  test("a restore of the record the Rust tier wrote answers without any request", async () => {
    const app: App = await open(ENTRY, {
      clock: { time: T0 },
      network: {},
      storage: { [STORE_KEY]: STORED_RECORD },
    });
    await app.press("id:reinstall");
    await app.waitFor(`text:restored: fid=${STORED_FID} refresh=stored-refresh`);
    await app.press("id:get-id");
    await app.waitFor(`text:id: ${STORED_FID}`);
    expect(app.requests()).toEqual([]);
  });

  test("the demo- project's refusal maps to a clear request-failed and persists nothing", async () => {
    const app: App = await open(ENTRY, {
      clock: { time: T0 },
      network: routes({
        status: 403,
        body: {
          error: {
            code: 403,
            message: "Firebase Installations service is disabled for this project",
            status: "PERMISSION_DENIED",
          },
        },
      }),
    });
    await app.press("id:get-id");
    await app.waitFor(
      'text:id: installations/request-failed: Create Installation request failed with error "403 PERMISSION_DENIED: Firebase Installations service is disabled for this project"',
    );
    await app.press("id:reinstall");
    await app.waitFor("text:restored: fid=none refresh=none");
    expect(app.storage()[STORE_KEY]).toBeUndefined();
  });

  test("a server failure and a transport failure map distinctly", async () => {
    const server: App = await open(ENTRY, {
      clock: { time: T0 },
      network: routes({ status: 500, body: { error: { code: 500, message: "backend" } } }),
    });
    await server.press("id:get-id");
    await server.waitFor(
      "text:id: installations/internal-error: the installations server failed (HTTP 500)",
    );

    const offline: App = await open(ENTRY, {
      clock: { time: T0 },
      network: routes({ status: 0, body: "", error: "the connection was reset" }),
    });
    await offline.press("id:get-id");
    await offline.waitFor(
      "text:id: core/network: Network request failed: the connection was reset",
    );
  });

  test("the native tier routes through the firebase.installations.* handlers", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      host: {
        handlers: {
          "firebase.installations.getId": async () => ({ id: "native-fid-1" }),
          "firebase.installations.getToken": async () => ({ token: "native-token-1" }),
        },
      },
    });
    await app.press("id:get-id");
    await app.waitFor("text:id: native-fid-1");
    await app.press("id:get-token");
    await app.waitFor("text:token: native-token-1");
    expect(app.host.calls()).toEqual([
      { name: "firebase.installations.getId", data: {} },
      { name: "firebase.installations.getToken", data: {} },
    ]);
    expect(app.requests()).toEqual([]);
  });

  test("a native host failure keeps the host error with its message", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      host: {
        handlers: {
          "firebase.installations.getId": async () => {
            throw new Error("FIS registration failed: fake project rejected");
          },
        },
      },
    });
    await app.press("id:get-id");
    await app.waitFor(
      "text:/^id: core\\/host-error \\(ERR_NSH_HOST_ERROR\\).*FIS registration failed: fake project rejected/",
    );
  });

  test("a native reply without the field is a host error", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      host: {
        handlers: {
          "firebase.installations.getId": async () => ({ nope: 1 }),
          "firebase.installations.getToken": async () => ({ token: "" }),
        },
      },
    });
    await app.press("id:get-id");
    await app.waitFor(
      "text:id: core/host-error: `firebase.installations.getId` answered without an id",
    );
    await app.press("id:get-token");
    await app.waitFor(
      "text:token: core/host-error: `firebase.installations.getToken` answered without a token",
    );
  });

  test("calls made at the same time share one registration and one token", async () => {
    const app: App = await open(ENTRY, { clock: { time: T0 }, network: routes(registerRoute()) });
    await app.press("id:listen");
    await app.press("id:together");
    await app.waitFor("text:together: true auth-token-1 auth-token-1");
    const registrations = app.requests();
    expect(registrations.length).toBe(1);
    const { fid } = JSON.parse(registrations[0].body ?? "{}") as { fid: string };
    await app.waitFor(`text:changes: ${fid}`);
  });

  test("refreshes made at the same time share one request", async () => {
    const app: App = await open(ENTRY, {
      clock: { time: T0 },
      network: routes(registerRoute(), tokenRoute("auth-token-2")),
      storage: { [STORE_KEY]: STORED_RECORD },
    });
    await app.press("id:together");
    await app.waitFor("text:together: true auth-token-2 auth-token-2");
    expect(app.requests().length).toBe(1);
  });

  test("a delete removes the installation from the service and the store", async () => {
    const app: App = await open(ENTRY, {
      clock: { time: T0 },
      network: { ...routes(registerRoute()), [`DELETE ${REGISTER_URL}/${STORED_FID}`]: { status: 200, body: {} } },
      storage: { [STORE_KEY]: STORED_RECORD },
    });
    await app.press("id:delete");
    await app.waitFor("text:delete: null");
    const sent = app.requests();
    expect(sent.length).toBe(1);
    expect(sent[0].method).toBe("DELETE");
    expect(header(sent[0], "Authorization")).toBe("FIS_v2 stored-refresh");
    expect(app.storage()[STORE_KEY]).toBeUndefined();

    await app.press("id:get-id");
    await app.waitFor("text:/^id: [cdef][A-Za-z0-9_-]{21}$/");
    expect(app.texts().some((text) => text.includes(STORED_FID))).toBe(false);
  });

  test("a delete the service refuses keeps the installation", async () => {
    const app: App = await open(ENTRY, {
      clock: { time: T0 },
      network: {
        [`DELETE ${REGISTER_URL}/${STORED_FID}`]: {
          status: 403,
          body: { error: { code: 403, message: "no", status: "PERMISSION_DENIED" } },
        },
      },
      storage: { [STORE_KEY]: STORED_RECORD },
    });
    await app.press("id:delete");
    await app.waitFor("text:/^delete: installations\\/request-failed/");
    expect(app.storage()[STORE_KEY]).toBe(STORED_RECORD);
  });

  test("an installation that is still registering is not deleted", async () => {
    const app: App = await open(ENTRY, { clock: { time: T0 }, network: routes(registerRoute()) });
    await app.press("id:delete-registering");
    await app.waitFor("text:pending: installations/delete-pending-registration 22");
  });

  test("a token the service no longer knows starts a new installation", async () => {
    const app: App = await open(ENTRY, {
      clock: { time: T0 },
      network: {
        ...routes(registerRoute()),
        [`POST ${TOKEN_GLOB}`]: { status: 401, body: { error: { code: 401, message: "gone", status: "UNAUTHENTICATED" } } },
      },
      storage: { [STORE_KEY]: STORED_RECORD },
    });
    await app.press("id:listen");
    await app.press("id:get-token");
    await app.waitFor("text:token: auth-token-1");
    const stored = JSON.parse(app.storage()[STORE_KEY] ?? "{}") as { fid: string };
    expect(stored.fid).not.toBe(STORED_FID);
    await app.waitFor(`text:changes: ${stored.fid}`);
  });

  test("a server failure is tried once more", async () => {
    let failures = 1;
    const register = registerRoute();
    const app: App = await open(ENTRY, {
      clock: { time: T0 },
      network: routes((request) =>
        failures-- > 0 ? { status: 503, body: { error: { code: 503, message: "busy" } } } : register(request),
      ),
    });
    await app.press("id:get-id");
    await app.waitFor("text:/^id: [cdef][A-Za-z0-9_-]{21}$/");
    expect(app.requests().length).toBe(2);
  });

  test("a store that rejects leaves an installation for this run", async () => {
    const app: App = await open(ENTRY, {
      clock: { time: T0 },
      network: { ...routes(registerRoute()), [`DELETE ${REGISTER_URL}/*`]: { status: 200, body: {} } },
    });
    await app.press("id:rejecting");
    await app.waitFor("text:rejecting: true null true");
  });

  test("the native tier deletes, refreshes by force and hears the id change", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      host: {
        handlers: {
          "firebase.installations.getToken": { token: "native-token-2" },
          "firebase.installations.delete": {},
        },
      },
    });
    await app.press("id:listen");
    await app.host.send("firebase.installations.idChanged", { app: "[DEFAULT]", id: "native-fid-2" });
    await app.host.send("firebase.installations.idChanged", { app: "other", id: "native-fid-3" });
    await app.waitFor("text:changes: native-fid-2");
    await app.press("id:unlisten");
    await app.host.send("firebase.installations.idChanged", { app: "[DEFAULT]", id: "native-fid-4" });
    await app.waitFor("text:changes: native-fid-2");
    await app.press("id:force");
    await app.waitFor("text:refresh: native-token-2");
    await app.press("id:delete");
    await app.waitFor("text:delete: null");
    expect(app.host.calls()).toEqual([
      { name: "firebase.installations.getToken", data: { forceRefresh: true } },
      { name: "firebase.installations.delete", data: {} },
    ]);
  });

  test("a host that owns the id but cannot delete it says so", async () => {
    const app: App = await open(ENTRY, {
      clock: {},
      host: { handlers: { "firebase.installations.getId": { id: "native-fid-1" } } },
    });
    await app.press("id:delete");
    await app.waitFor("text:/^delete: core\\/unavailable/");
    expect(app.requests()).toEqual([]);
  });
});
