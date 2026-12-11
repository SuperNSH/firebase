import { mount, signal, Text, View } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import {
  connectStorageEmulator,
  deleteObject,
  type FirebaseStorage,
  getBlob,
  getBytes,
  getDownloadURL,
  getMetadata,
  getStorage,
  getStream,
  list,
  listAll,
  mapStatusError,
  parseListResult,
  putFile,
  ref,
  SERVER_FILE_WRONG_SIZE,
  setMaxDownloadRetryTime,
  setMaxOperationRetryTime,
  setMaxUploadRetryTime,
  StringFormat,
  type TaskSnapshot,
  TaskState,
  updateMetadata,
  uploadBytes,
  uploadBytesResumable,
  uploadString,
  writeToFile,
} from "nsh-firebase/storage";
import { VECTORS } from "./contract/storage-vectors";

const app = initializeApp(demoOptions(), "storage-cases");

const letters = (length: number) => new Uint8Array(length).fill(65);

async function codeOf(work: () => unknown): Promise<string> {
  try {
    await work();
    return "none";
  } catch (error) {
    return (error as { code?: string }).code ?? String(error);
  }
}

async function textOf(stream: ReadableStream<Uint8Array>): Promise<string> {
  let text = "";
  for await (const chunk of stream) text += new TextDecoder().decode(chunk);
  return text;
}

const CASES: Record<string, (storage: FirebaseStorage) => Promise<unknown>> = {
  urls: async (storage) =>
    Promise.all(
      VECTORS.urls.map(async ({ url, bucket, path, code }) => {
        if (code !== undefined) return (await codeOf(() => storage.refFromURL(url))) === code;
        const reference = storage.refFromURL(url);
        return reference.bucket === bucket && reference.fullPath === path;
      }),
    ),
  refs: async (storage) =>
    VECTORS.refs.map((vector) => {
      const reference = ref(storage, vector.path);
      const child = ref(reference, vector.child);
      return (
        reference.fullPath === vector.fullPath &&
        reference.name === vector.name &&
        (reference.parent?.fullPath ?? null) === vector.parent &&
        reference.root.fullPath === "" &&
        reference.toString() === `gs://${reference.bucket}/${vector.fullPath}` &&
        child.fullPath === vector.childPath &&
        ref(reference) === reference &&
        reference.storage === storage
      );
    }),
  strings: async (storage) =>
    Promise.all(
      VECTORS.strings.map(async ({ format, text, code }, index) => {
        const upload = () => uploadString(ref(storage, `strings/${index}`), text, format as StringFormat);
        return code === undefined ? (await upload()).state : (await codeOf(upload)) === code;
      }),
    ),
  statuses: async () => VECTORS.statuses.map(({ status, body, code }) => mapStatusError(status, "a", body).code === code),
  lists: async () =>
    VECTORS.lists.map((vector) => {
      const { prefixes, items, nextPageToken } = parseListResult(vector.page);
      return JSON.stringify([prefixes, items, nextPageToken]) === JSON.stringify([vector.prefixes, vector.items, vector.nextPageToken]);
    }),
  "pause-twice": async (storage) => {
    const task = uploadBytesResumable(ref(storage, "st/big.bin"), letters(1_000_000));
    const states: string[] = [];
    let pauses = 0;
    task.on("state_changed", ({ state, bytesTransferred }) => {
      if (states.at(-1) !== state) states.push(state);
      if (state !== "running" || bytesTransferred < 262_144 * (pauses + 1) || pauses === 2) return;
      pauses += 1;
      task.pause();
      setTimeout(() => task.resume(), 100);
    });
    const session = () => task.sessionUrl;
    const { state, bytesTransferred, metadata } = await task;
    return [state, bytesTransferred, metadata.fullPath, states.join(" "), session() !== null];
  },
  "resume-at-once": async (storage) => {
    const task = ref(storage, "st/big.bin").upload(letters(300_000));
    const answers = [task.resume(), task.pause(), task.pause(), task.resume(), task.resume()];
    const { state } = await task;
    return [state, ...answers, task.pause(), task.resume(), task.cancel()];
  },
  "cancel-last-slice": async (storage) => {
    const task = ref(storage, "st/big.bin").upload(letters(600_000));
    const code = codeOf(() => task.result);
    await new Promise<void>((resolve) => {
      task.on("state_changed", ({ bytesTransferred }) => {
        if (bytesTransferred === 262_144) setTimeout(resolve, 0);
      });
    });
    const canceled = task.cancel();
    return [canceled, await code, task.snapshot.state, task.cancel()];
  },
  "cancel-paused": async (storage) => {
    const task = ref(storage, "st/big.bin").upload(letters(600_000));
    task.pause();
    return [task.cancel(), await codeOf(() => task.result), task.resume(), task.snapshot.state];
  },
  observers: async (storage) => {
    const heard: string[] = [];
    const task = uploadBytesResumable(ref(storage, "st/small.txt"), letters(10), { contentType: "text/plain" });
    const before = task.snapshot;
    const stop = task.on("state_changed", () => heard.push("stopped"));
    stop();
    const subscribe = task.on("state_changed");
    subscribe({ next: (snapshot: TaskSnapshot) => heard.push(snapshot.state), complete: () => heard.push("complete") });
    task.on("state_changed", () => {
      throw new Error("an observer's own failure");
    });
    const done = await task.then((snapshot) => snapshot);
    const late = new Promise((resolve) => task.on("state_changed", null, null, () => resolve("late complete")));
    return [
      before.state,
      before.metadata.contentType,
      before.ref.fullPath,
      before.task === task,
      done.state === TaskState.SUCCESS,
      done.bytesTransferred,
      heard.join(" "),
      await late,
      await codeOf(() => task.on("progress" as "state_changed")),
    ];
  },
  "observe-failure": async (storage) => {
    const task = ref(storage, "st/denied.txt").upload(letters(10));
    const heard = new Promise((resolve) => task.on("state_changed", null, (error) => resolve(error.code)));
    const caught = await task.catch((error) => error.code);
    return [await heard, caught, task.snapshot.state, task.snapshot.error?.code];
  },
  upload: async (storage) => {
    const { metadata, ref: reference } = await uploadBytes(ref(storage, "st/a.txt"), letters(300_000));
    return [metadata.size, reference.fullPath];
  },
  "upload-code": async (storage) => codeOf(() => uploadBytes(ref(storage, "st/a.txt"), letters(300_000))),
  "upload-limited": async (storage) => {
    await setMaxUploadRetryTime(storage, 3000);
    return [storage.maxUploadRetryTime, await codeOf(() => uploadBytes(ref(storage, "st/a.txt"), letters(10)))];
  },
  empty: async (storage) => {
    const { metadata } = await uploadBytes(ref(storage, "st/empty"), new Uint8Array(0));
    const bytes = await getBytes(ref(storage, "st/empty"), 10);
    return [metadata.size, bytes.byteLength, await textOf(getStream(ref(storage, "st/empty")))];
  },
  blob: async (storage) => {
    const blob = new Blob([letters(300_000)], { type: "text/css" });
    const { metadata } = await ref(storage, "st/blob.css").putBlob(blob);
    const buffer = await uploadBytes(ref(storage, "st/buffer"), letters(7).buffer as ArrayBuffer);
    return [metadata.size, buffer.metadata.size];
  },
  "broken-blob": async (storage) => {
    const blob = new Blob([letters(10)]);
    Object.defineProperty(blob, "slice", {
      value: () => {
        throw new Error("the blob is gone");
      },
    });
    return codeOf(() => uploadBytes(ref(storage, "st/broken"), blob));
  },
  "resume-session": async (storage) =>
    codeOf(() => ref(storage, "st/big.bin").resumeUpload(letters(600_000), "http://127.0.0.1:19199/upload/old").result),
  "wrong-size-code": async () => SERVER_FILE_WRONG_SIZE,
  checksum: async (storage) =>
    codeOf(() => uploadBytes(ref(storage, "st/sum.txt"), letters(10), { md5Hash: "AAAAAAAAAAAAAAAAAAAAAA==" })),
  bytes: async (storage) => {
    const reference = ref(storage, "st/file.txt");
    const decode = (bytes: ArrayBuffer) => new TextDecoder().decode(bytes);
    return [
      decode(await getBytes(reference)),
      decode(await getBytes(reference, 4)),
      decode(await getBytes(reference, 0)),
      await (await getBlob(reference, 6)).text(),
      await textOf(getStream(reference)),
      await textOf(getStream(reference, 3)),
      await codeOf(() => getBytes(reference, -1)),
      await codeOf(() => getStream(reference, 1.5)),
    ];
  },
  "stream-code": async (storage) => codeOf(() => textOf(getStream(ref(storage, "st/none.txt")))),
  list: async (storage) => {
    const page = await list(ref(storage, "st"), { maxResults: 1 });
    const all = await listAll(ref(storage, "st"));
    const codes = [0, 1001, 1.5].map((maxResults) => codeOf(() => list(ref(storage, "st"), { maxResults })));
    return [
      page.items.map(String),
      page.nextPageToken,
      all.items.map(String),
      all.prefixes.map((prefix) => prefix.fullPath),
      "nextPageToken" in all,
      ...(await Promise.all(codes)),
    ];
  },
  metadata: async (storage) => {
    const reference = ref(storage, "st/file.txt");
    const changed = await updateMetadata(reference, { cacheControl: null, customMetadata: { a: "b" } });
    const read = await getMetadata(reference);
    const code = await codeOf(() => updateMetadata(reference, { md5Hash: "x" }));
    const url = await codeOf(() => getDownloadURL(reference));
    await deleteObject(reference);
    return [changed.customMetadata, read.size, code, url, await codeOf(() => getMetadata(reference))];
  },
  roots: async (storage) => [
    await codeOf(() => getMetadata(ref(storage))),
    await codeOf(() => uploadBytes(ref(storage), letters(1))),
    await codeOf(() => writeToFile(ref(storage), "x").result),
  ],
  "read-code": async (storage) => codeOf(() => getMetadata(ref(storage, "st/file.txt"))),
  "read-limited": async (storage) => {
    await setMaxOperationRetryTime(storage, 3000);
    await setMaxDownloadRetryTime(storage, 0);
    return [
      await codeOf(() => getMetadata(ref(storage, "st/file.txt"))),
      await codeOf(() => getBytes(ref(storage, "st/file.txt"))),
      storage.maxOperationRetryTime,
      storage.maxDownloadRetryTime,
      await codeOf(() => setMaxUploadRetryTime(storage, -1)),
      await codeOf(() => setMaxUploadRetryTime(storage, Number.NaN)),
    ];
  },
  buckets: async (storage) => {
    const other = getStorage(app, "gs://other");
    const { storageBucket: _, emulator: __, ...options } = demoOptions();
    const bare = initializeApp({ ...options }, "storage-bare");
    const moved = getStorage(bare, "moved");
    connectStorageEmulator(moved, "127.0.0.1", 19199, { mockUserToken: "mock" });
    return [
      getStorage(app) === getStorage(app),
      getStorage(app, "gs://other/") === other,
      other.bucket,
      storage.refFromURL("gs://other/x").bucket,
      (await getMetadata(ref(other, "st/file.txt"))).size,
      (await getMetadata(ref(moved, "st/file.txt"))).size,
      await codeOf(() => getStorage(app, "gs://other/path")),
      await codeOf(() => getStorage(bare)),
      await codeOf(() => ref(ref(storage, "a"), "gs://other/x")),
      await codeOf(() => connectStorageEmulator(storage, "", 0)),
    ];
  },
  tokens: async (storage) => {
    app.setAuthTokenProvider(async () => "app-id-token");
    app.setAppCheckTokenProvider(async () => "app-check-token");
    await getMetadata(ref(storage, "st/file.txt"));
    await uploadBytes(ref(storage, "st/a.txt"), letters(3));
    return "sent";
  },
  files: async (storage) => [
    await codeOf(() => putFile(ref(storage, "st/a.txt"), "/not/granted.txt").result),
    await codeOf(() => putFile(ref(storage, "st/a.txt"), "content://media/1").result),
    await codeOf(() => putFile(ref(storage, "st/a.txt"), "ph://1").result),
    await codeOf(() => writeToFile(ref(storage, "st/file.txt"), "/not/granted.txt").result),
  ],
  "live-resume": async (storage) => {
    const reference = ref(storage, "st/live-resume.bin");
    const task = uploadBytesResumable(reference, letters(1_000_000));
    let pauses = 0;
    task.on("state_changed", ({ state, bytesTransferred }) => {
      if (state !== "running" || bytesTransferred < 262_144 * (pauses + 1) || pauses === 2) return;
      pauses += 1;
      task.pause();
      setTimeout(() => task.resume(), 200);
    });
    const { state } = await task;
    const bytes = new Uint8Array(await getBytes(reference));
    const same = bytes.length === 1_000_000 && bytes.every((byte) => byte === 65);
    await deleteObject(reference);
    return [state, pauses, same];
  },
  "live-cancel": async (storage) => {
    const reference = ref(storage, "st/live-cancel.bin");
    const task = uploadBytesResumable(reference, letters(700_000));
    const code = codeOf(() => task.result);
    const last = await new Promise<number>((resolve) => {
      task.on("state_changed", ({ bytesTransferred }) => {
        if (bytesTransferred === 262_144) resolve(task.snapshot.totalBytes - bytesTransferred);
      });
    });
    const canceled = task.cancel();
    await new Promise((resolve) => setTimeout(resolve, 500));
    return [last, canceled, await code, task.snapshot.state, await codeOf(() => getMetadata(reference))];
  },
  "live-list": async (storage) => {
    const folder = ref(storage, "st/live-list");
    const names = ["a.txt", "b.txt", "c.txt", "inner/d.txt"];
    for (const name of names) await uploadString(ref(folder, name), name);
    const first = await list(folder, { maxResults: 2 });
    const second = await list(folder, { maxResults: 2, pageToken: first.nextPageToken });
    const all = await listAll(folder);
    for (const name of names) await deleteObject(ref(folder, name));
    return [
      first.items.length + first.prefixes.length,
      first.nextPageToken !== undefined,
      second.items.length + second.prefixes.length > 0,
      all.items.map((item) => item.name),
      all.prefixes.map((prefix) => prefix.name),
      (await listAll(folder)).items.length,
    ];
  },
  "live-reads": async (storage) => {
    const reference = ref(storage, "st/live-reads.css");
    const { metadata } = await uploadString(reference, "data:text/css;base64,aGVsbG8gd29ybGQ=", "data_url");
    const changed = await updateMetadata(reference, { customMetadata: { who: "test" }, cacheControl: "no-store" });
    const part = new TextDecoder().decode(await getBytes(reference, 5));
    const whole = await textOf(getStream(reference));
    const empty = ref(storage, "st/live-empty");
    const nothing = (await uploadBytes(empty, new Uint8Array(0))).metadata.size;
    const read = (await getBytes(empty, 10)).byteLength;
    const sum = await codeOf(() =>
      uploadBytes(ref(storage, "st/live-sum"), letters(3), { md5Hash: "AAAAAAAAAAAAAAAAAAAAAA==" }),
    );
    await deleteObject(reference);
    await deleteObject(empty);
    return [metadata.contentType, changed.customMetadata, changed.cacheControl, part, whole, nothing, read, sum];
  },
};

function StorageCases() {
  const line = signal("ready");
  const run = (name: string) => {
    line.set("running");
    const storage = getStorage(app);
    CASES[name]!(storage).then(
      (result) => line.set(`result ${JSON.stringify(result)}`),
      (error) => line.set(`result "failed ${(error as { code?: string }).code ?? error}"`),
    );
  };
  return (
    <View class="flex-1 gap-1 bg-background">
      <Text>{line()}</Text>
      <Each of={Object.keys(CASES)}>
        {(name) => (
          <View testID={name()} role="button" onPress={() => run(name())}>
            <Text class="text-foreground">{name()}</Text>
          </View>
        )}
      </Each>
    </View>
  );
}

mount(StorageCases);
