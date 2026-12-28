import { expect, open, test } from "nsh/test";
import { StorageServer } from "../storage-server";

async function run(name: string, server = new StorageServer()): Promise<unknown> {
  const app = await open("./App.tsx", { network: server.routes });
  await app.press(`id:${name}`);
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("result ")), { timeout: 20_000 });
  return JSON.parse(app.texts().find((text) => text.startsWith("result "))!.slice("result ".length));
}

test("a file goes up and comes down", async () => {
  const server = new StorageServer();
  expect(await run("round-trip", server)).toEqual(["success", 700_000, "success", 700_000, true]);
  const start = server.seen.find((request) => request.command === "start")!;
  expect(start.headers["x-goog-upload-header-content-type"]).toBe("text/css");
  const ranges = server.seen.map((request) => request.headers["range"]).filter((range) => range !== undefined);
  expect(ranges).toEqual(["bytes=0-262143", "bytes=262144-699999"]);
});

test("a download goes on after a pause", async () => {
  const server = new StorageServer();
  server.put("st/file.txt", "A".repeat(600_000));
  const isRest = ({ headers }: { headers: Record<string, string> }) => headers["range"]?.startsWith("bytes=262144-") === true;
  server.once(isRest, { status: 206, body: "A".repeat(337_856), delay: 1000 });
  expect(await run("pause-download", server)).toEqual([true, true, "success", 600_000]);
});

test("a canceled download writes no file", async () => {
  const server = new StorageServer();
  server.put("st/file.txt", "A");
  expect(await run("cancel-download", server)).toEqual([true, "storage/canceled", false]);
});

test("a missing file and a missing object have their own codes", async () => {
  const missing = "storage/file-not-found";
  expect(await run("missing")).toEqual([missing, missing, "storage/object-not-found", false]);
});

test("the native module's chunks move files past the fs limits", async () => {
  const server = new StorageServer();
  server.put("st/large.bin", "A".repeat(9_000_000));
  expect(await run("module-files", server)).toEqual(["success", 9_000_000, "success", 700_000, true]);
});

test("a download the module cannot finish keeps the old file", async () => {
  const server = new StorageServer();
  server.put("st/large.bin", "A".repeat(600_000));
  expect(await run("module-failed", server)).toEqual(["storage/unknown", [107, 101, 112, 116], false]);
});

test("a download canceled with the module keeps the old file", async () => {
  const server = new StorageServer();
  server.put("st/large.bin", "A".repeat(600_000));
  const isRest = ({ headers }: { headers: Record<string, string> }) => headers["range"]?.startsWith("bytes=262144-") === true;
  server.once(isRest, { status: 206, body: "A".repeat(337_856), delay: 1000 });
  expect(await run("module-canceled", server)).toEqual(["storage/canceled", [107, 101, 112, 116], false]);
});

test("a download that fails keeps the old file", async () => {
  const server = new StorageServer();
  server.put("st/file.txt", "A".repeat(600_000));
  const startsAt = (start: number) => ({ headers }: { headers: Record<string, string> }) =>
    headers["range"]?.startsWith(`bytes=${start}-`) === true;
  server.once(startsAt(0), { status: 206, headers: { ETag: "one" }, body: "A".repeat(262_144) });
  server.once(startsAt(262_144), { status: 206, headers: { ETag: "two" }, body: "A".repeat(337_856) });
  expect(await run("failed-download", server)).toEqual(["storage/unknown", "kept", false]);
});

test("the copy of a picked file is deleted after the upload", async () => {
  const server = new StorageServer();
  const app = await open("./App.tsx", {
    platform: "ios",
    network: server.routes,
    host: {
      handlers: {
        "firebase.core.capabilities": {
          protocol: 2,
          platform: "ios",
          sdkVersion: "13.5.0",
          products: [],
          features: ["files"],
          configured: true,
        },
        "firebase.storage.copyUri": () => ({ path: "picked.txt", size: 5 }),
      },
    },
  });
  await app.press("id:picked");
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("result ")), { timeout: 20_000 });
  expect(app.texts().find((text) => text.startsWith("result "))).toBe('result ["success",false]');
});

test("a file larger than TypeScript can write is refused before it downloads", async () => {
  const server = new StorageServer();
  server.put("st/large.bin", "", { size: "9000000" });
  expect(await run("too-large", server)).toBe("storage/invalid-argument");
  expect(server.seen.length).toBe(1);
});
