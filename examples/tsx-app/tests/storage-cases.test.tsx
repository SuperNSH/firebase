import { describe, expect, open, test } from "nsh/test";
import { VECTORS } from "./contract/storage-vectors";
import { type SeenRequest, StorageServer } from "./storage-server";

async function run(name: string, server = new StorageServer(), timeout = 30_000): Promise<unknown> {
  const app = await open("./storage-cases-app.tsx", { clock: {}, network: server.routes });
  await app.press(`id:${name}`);
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("result ")), { timeout });
  return JSON.parse(app.texts().find((text) => text.startsWith("result "))!.slice("result ".length));
}

function withFile(body = "file-bytes", metadata: Record<string, unknown> = {}): StorageServer {
  const server = new StorageServer();
  server.put("st/file.txt", body, metadata);
  return server;
}

const isFinalSlice = (request: SeenRequest) => request.command === "upload, finalize";
const isSlice = (request: SeenRequest) => request.command.startsWith("upload");
const isMetadata = (request: SeenRequest) => request.method === "GET" && !request.url.includes("alt=media");
const everyTrue = (answers: unknown) => (answers as unknown[]).filter((answer) => answer !== true);

describe("storage references", () => {
  test("URLs name their bucket and path", async () => {
    expect(everyTrue(await run("urls"))).toEqual([]);
  });

  test("references know their parent, name and children", async () => {
    expect(everyTrue(await run("refs"))).toEqual([]);
  });

  test("buckets have an instance each and the emulator is connected by call", async () => {
    const server = withFile();
    expect(await run("buckets", server)).toEqual([
      true,
      true,
      "other",
      "other",
      10,
      10,
      "storage/invalid-argument",
      "storage/no-default-bucket",
      "storage/invalid-argument",
      "storage/invalid-argument",
    ]);
    expect(server.seen.map((request) => request.url.split("?")[0])).toEqual([
      "http://127.0.0.1:19199/v0/b/other/o/st%2Ffile.txt",
      "http://127.0.0.1:19199/v0/b/moved/o/st%2Ffile.txt",
    ]);
    expect(server.seen[1]!.headers["authorization"]).toBe("Firebase mock");
  });

  test("the root of a bucket is not an object", async () => {
    const server = new StorageServer();
    const invalid = "storage/invalid-argument";
    expect(await run("roots", server)).toEqual([invalid, invalid, invalid]);
    expect(server.seen).toEqual([]);
  });
});

describe("storage tasks", () => {
  test("pause and resume twice go on from the same session", async () => {
    const server = new StorageServer();
    expect(await run("pause-twice", server)).toEqual([
      "success",
      1_000_000,
      "st/big.bin",
      "running paused running paused running",
      true,
    ]);
    expect(server.sessions.size).toBe(1);
    expect(server.objects.get("st/big.bin")!.body.length).toBe(1_000_000);
  });

  test("a pause resumed at once ends, and a finished task takes no command", async () => {
    expect(await run("resume-at-once")).toEqual(["success", false, true, false, true, false, false, false, false]);
  });

  test("a cancel in the last slice ends canceled and tells the server", async () => {
    const server = new StorageServer();
    server.once(isFinalSlice, { status: 200, headers: { "X-Goog-Upload-Status": "final" }, body: "{}", delay: 1000 });
    expect(await run("cancel-last-slice", server)).toEqual([true, "storage/canceled", "canceled", false]);
    expect(server.commands()).toEqual(["start", "query", "upload", "upload, finalize", "cancel"]);
  });

  test("a paused task can be canceled", async () => {
    expect(await run("cancel-paused")).toEqual([true, "storage/canceled", false, "canceled"]);
  });

  test("observers hear the task and cannot break it", async () => {
    expect(await run("observers")).toEqual([
      "running",
      "text/plain",
      "st/small.txt",
      true,
      true,
      10,
      "running complete",
      "late complete",
      "storage/invalid-argument",
    ]);
  });

  test("a failure reaches the observers and the promise", async () => {
    const server = new StorageServer();
    server.always((request) => request.command === "start", { status: 403, body: "" });
    const denied = "storage/unauthorized";
    expect(await run("observe-failure", server)).toEqual([denied, denied, "error", denied]);
  });

  test("an upload goes on after a 503, a 429, a 408 and a lost connection", async () => {
    const server = new StorageServer();
    server.once((request) => request.command === "start", { status: 503, body: "" });
    server.once((request) => request.command === "query", { status: 429, body: "" });
    server.once(isSlice, { status: 408, body: "" });
    server.once(isFinalSlice, { error: "connection reset" });
    expect(await run("upload", server)).toEqual([300_000, "st/a.txt"]);
    expect(server.objects.get("st/a.txt")!.body.length).toBe(300_000);
    expect(server.commands().filter((command) => command === "start").length).toBe(2);
  });

  test("an upload that keeps failing ends at its retry time", async () => {
    const server = new StorageServer();
    server.always(isSlice, { status: 503, body: "" });
    expect(await run("upload-limited", server)).toEqual([3000, "storage/retry-limit-exceeded"]);
    expect(server.commands().filter((command) => command !== "start" && command !== "query").length).toBeGreaterThan(1);
  });

  test("a refusal is not retried", async () => {
    const server = new StorageServer();
    server.always(isSlice, { status: 403, body: "" });
    expect(await run("upload-code", server)).toBe("storage/unauthorized");
    expect(server.commands()).toEqual(["start", "query", "upload"]);
  });

  test("an upload whose last answer was lost is confirmed from its metadata", async () => {
    const server = new StorageServer();
    server.put("st/big.bin", "A".repeat(600_000));
    server.sessions.set("http://127.0.0.1:19199/upload/old", {
      name: "st/big.bin",
      body: "A".repeat(600_000),
      final: true,
    });
    expect(await run("resume-session", server)).toBe("none");
    expect(server.commands()).toEqual(["query"]);
  });

  test("a session of another size is refused", async () => {
    const server = new StorageServer();
    server.sessions.set("http://127.0.0.1:19199/upload/old", {
      name: "st/big.bin",
      body: "A".repeat(600_001),
      final: false,
    });
    expect(await run("resume-session", server)).toBe(await run("wrong-size-code"));
    expect(await run("wrong-size-code")).toBe("storage/server-file-wrong-size");
  });

  test("an object with another checksum is refused", async () => {
    const server = new StorageServer();
    server.once(isFinalSlice, {
      status: 200,
      headers: { "X-Goog-Upload-Status": "final" },
      body: JSON.stringify({ name: "st/sum.txt", md5Hash: "BBBBBBBBBBBBBBBBBBBBBB==" }),
    });
    expect(await run("checksum", server)).toBe("storage/invalid-checksum");
  });

  test("an empty object uploads and downloads", async () => {
    expect(await run("empty")).toEqual([0, 0, ""]);
  });

  test("blobs upload with their type and buffers without one", async () => {
    const server = new StorageServer();
    expect(await run("blob", server)).toEqual([300_000, 7]);
    const types = server.seen
      .filter((request) => request.command === "start")
      .map((request) => request.headers["x-goog-upload-header-content-type"]);
    expect(types).toEqual(["text/css", "application/octet-stream"]);
  });

  test("a blob that cannot be sliced has its own code", async () => {
    expect(await run("broken-blob")).toBe("storage/cannot-slice-blob");
  });

  test("strings decode by their format", async () => {
    const server = new StorageServer();
    const answers = await run("strings", server);
    expect(everyTrue((answers as unknown[]).map((answer) => answer === true || answer === "success"))).toEqual([]);
    const starts = server.seen.filter((request) => request.command === "start").map((request) => JSON.parse(request.body));
    VECTORS.strings.forEach((vector, index) => {
      if (vector.code !== undefined) return;
      expect(server.objects.get(`strings/${index}`)!.body).toBe(vector.decoded);
      const { contentType } = starts.find((start) => start.name === `strings/${index}`);
      expect(contentType).toBe(vector.contentType ?? "application/octet-stream");
    });
  });
});

describe("storage operations", () => {
  test("statuses map to their codes", async () => {
    expect(everyTrue(await run("statuses"))).toEqual([]);
  });

  test("list pages skip what is not an object", async () => {
    expect(everyTrue(await run("lists"))).toEqual([]);
  });

  test("bytes, blobs and streams stop at their largest size", async () => {
    const server = withFile("file-bytes");
    expect(await run("bytes", server)).toEqual([
      "file-bytes",
      "file",
      "",
      "file-b",
      "file-bytes",
      "fil",
      "storage/invalid-argument",
      "storage/invalid-argument",
    ]);
    const ranges = server.seen.filter((request) => request.url.includes("alt=media")).map((request) => request.headers["range"]);
    expect(ranges).toEqual([undefined, "bytes=0-3", "bytes=0-0", "bytes=0-5", "bytes=0-9", "bytes=0-2"]);
  });

  test("a stream of a missing object fails with its code", async () => {
    expect(await run("stream-code")).toBe("storage/object-not-found");
  });

  test("a list page has references, and listAll reads every page", async () => {
    const server = new StorageServer();
    for (const name of ["a", "b", "c", "d", "e"]) server.put(`st/${name}`, name);
    const item = (name: string) => `gs://demo-nsh.firebasestorage.app/st/${name}`;
    const invalid = "storage/invalid-argument";
    expect(await run("list", server)).toEqual([
      [item("a")],
      "1",
      ["a", "b", "c", "d", "e"].map(item),
      ["st/inner"],
      false,
      invalid,
      invalid,
      invalid,
    ]);
  });

  test("metadata changes, clears and is gone with its object", async () => {
    const server = withFile();
    expect(await run("metadata", server)).toEqual([
      { a: "b" },
      10,
      "storage/invalid-argument",
      "storage/no-download-token",
      "storage/object-not-found",
    ]);
    const patch = server.seen.find((request) => request.method === "PATCH")!;
    expect(JSON.parse(patch.body)).toEqual({ cacheControl: null, metadata: { a: "b" } });
  });

  test("an operation is retried after a 503 and a lost connection", async () => {
    const server = withFile();
    server.once(isMetadata, { status: 503, body: "" });
    server.once(isMetadata, { error: "connection reset" });
    expect(await run("read-code", server)).toBe("none");
    expect(server.seen.length).toBe(3);
  });

  test("operations and downloads end at their own retry times", async () => {
    const server = withFile();
    server.always((request) => request.method === "GET", { status: 503, body: "" });
    const limit = "storage/retry-limit-exceeded";
    const invalid = "storage/invalid-argument";
    expect(await run("read-limited", server)).toEqual([limit, limit, 3000, 0, invalid, invalid]);
  });

  test("a body that is not JSON has a storage code", async () => {
    const server = withFile();
    server.always(isMetadata, { status: 200, body: "<html>" });
    expect(await run("read-code", server)).toBe("storage/unknown");
  });

  test("requests carry the app's tokens", async () => {
    const server = withFile();
    expect(await run("tokens", server)).toBe("sent");
    const missing = server.seen.filter(
      ({ headers }) =>
        headers["authorization"] !== "Firebase app-id-token" ||
        headers["x-firebase-appcheck"] !== "app-check-token" ||
        headers["x-firebase-gmpid"] !== "1:000000000000:web:demo-nsh",
    );
    expect(missing).toEqual([]);
    expect(server.seen.length).toBeGreaterThan(3);
  });

  test("files the app may not read and URIs without a native module fail with a code", async () => {
    expect(await run("files", withFile())).toEqual([
      "core/access-denied",
      "core/unavailable",
      "core/unavailable",
      "core/access-denied",
    ]);
  });
});
