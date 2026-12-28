import { exists, readFile, unlink, writeFile } from "fs/promises";
import { mount, signal, Text, View } from "nsh";
import { demoOptions, initializeApp, useNative } from "nsh-firebase/core";
import { deleteObject, getStorage, putFile, ref, writeToFile } from "nsh-firebase/storage";

const storage = getStorage(initializeApp(demoOptions(), "storage-files"));

const UP = "storage-up.css";
const DOWN = "storage-down.css";
const SIZE = 700_000;

async function codeOf(result: Promise<unknown>): Promise<string> {
  return result.then(
    () => "none",
    (error: { code?: string }) => error.code ?? String(error),
  );
}

const KEPT = [107, 101, 112, 116];

function moduleInMemory(failAt = Infinity) {
  const files = new Map<string, Uint8Array>();
  let reads = 0;
  useNative({
    available: () => false,
    capabilities: () => "{}",
    call: async () => "{}",
    listen: () => () => {},
    async readFile(path: string, offset: number, length: number) {
      reads += 1;
      return (await readFile(path)).slice(offset, offset + length);
    },
    async writeFile(path: string, offset: number, bytes: Uint8Array) {
      const held = offset === 0 ? new Uint8Array(0) : files.get(path)!;
      if (held.length !== offset) throw new Error("a chunk out of place");
      if (offset >= failAt) throw new Error("the disk is full");
      const next = new Uint8Array(offset + bytes.length);
      next.set(held);
      next.set(bytes, offset);
      files.set(path, next);
    },
    async renameFile(from: string, to: string) {
      const held = files.get(from);
      if (!held) throw new Error("no file to move");
      files.set(to, held);
      files.delete(from);
    },
    async removeFile(path: string) {
      files.delete(path);
    },
  } as Parameters<typeof useNative>[0]);
  return { files, reads: () => reads };
}

const CASES: Record<string, () => Promise<unknown>> = {
  "module-files": async () => {
    const module = moduleInMemory();
    const downloaded = await writeToFile(ref(storage, "st/large.bin"), DOWN);
    await writeFile(UP, "A".repeat(SIZE));
    const uploaded = await putFile(ref(storage, "st/round-trip.css"), UP);
    await unlink(UP);
    return [downloaded.state, module.files.get(DOWN)?.length, uploaded.state, uploaded.bytesTransferred, module.reads() > 0];
  },
  "module-failed": async () => {
    const module = moduleInMemory(1);
    module.files.set(DOWN, new Uint8Array(KEPT));
    const code = await codeOf(writeToFile(ref(storage, "st/large.bin"), DOWN).result);
    return [code, [...module.files.get(DOWN)!], module.files.has(`${DOWN}.part`)];
  },
  "module-canceled": async () => {
    const module = moduleInMemory();
    module.files.set(DOWN, new Uint8Array(KEPT));
    const download = writeToFile(ref(storage, "st/large.bin"), DOWN);
    const code = codeOf(download.result);
    await new Promise<void>((resolve) => {
      download.on("state_changed", ({ bytesTransferred }) => {
        if (bytesTransferred > 0) resolve();
      });
    });
    download.cancel();
    await new Promise((resolve) => setTimeout(resolve, 500));
    return [await code, [...module.files.get(DOWN)!], module.files.has(`${DOWN}.part`)];
  },
  "failed-download": async () => {
    await writeFile(DOWN, "kept");
    const code = await codeOf(writeToFile(ref(storage, "st/file.txt"), DOWN).result);
    const kept = await readFile(DOWN, "utf8");
    await unlink(DOWN);
    return [code, kept, await exists(`${DOWN}.part`)];
  },
  picked: async () => {
    await writeFile("picked.txt", "bytes");
    const uploaded = await putFile(ref(storage, "st/picked.txt"), "content://media/1");
    return [uploaded.state, await exists("picked.txt")];
  },
  "round-trip": async () => {
    await writeFile(UP, "A".repeat(SIZE));
    const reference = ref(storage, "st/round-trip.css");
    const uploaded = await putFile(reference, UP);
    const download = writeToFile(reference, DOWN);
    const progress: number[] = [];
    download.on("state_changed", ({ bytesTransferred }) => progress.push(bytesTransferred));
    const downloaded = await download;
    const same = (await readFile(DOWN, "utf8")) === "A".repeat(SIZE) && !(await exists(`${DOWN}.part`));
    await deleteObject(reference);
    await unlink(UP);
    await unlink(DOWN);
    return [uploaded.state, uploaded.bytesTransferred, downloaded.state, progress.at(-1), same];
  },
  "pause-download": async () => {
    const download = writeToFile(ref(storage, "st/file.txt"), DOWN);
    await new Promise<void>((resolve) => {
      download.on("state_changed", ({ bytesTransferred }) => {
        if (bytesTransferred > 0) resolve();
      });
    });
    const paused = download.pause();
    await new Promise((resolve) => setTimeout(resolve, 2000));
    const resumed = download.resume();
    const { state } = await download;
    const { length } = await readFile(DOWN);
    await unlink(DOWN);
    return [paused, resumed, state, length];
  },
  "cancel-download": async () => {
    const download = writeToFile(ref(storage, "st/file.txt"), DOWN);
    const code = codeOf(download.result);
    return [download.cancel(), await code, await exists(DOWN)];
  },
  missing: async () => [
    await codeOf(putFile(ref(storage, "st/a.txt"), "no-such-file.txt").result),
    await codeOf(putFile(ref(storage, "st/a.txt"), ".").result),
    await codeOf(writeToFile(ref(storage, "st/none.txt"), DOWN).result),
    await exists(DOWN),
  ],
  "too-large": async () => codeOf(writeToFile(ref(storage, "st/large.bin"), DOWN).result),
};

function StorageFiles() {
  const line = signal("ready");
  const run = (name: string) => {
    CASES[name]!().then(
      (result) => line.set(`result ${JSON.stringify(result)}`),
      (error) => line.set(`result "failed ${(error as { code?: string }).code ?? error}"`),
    );
  };
  return (
    <View class="flex-1 gap-1">
      <Text>{line()}</Text>
      <Each of={Object.keys(CASES)}>
        {(name) => (
          <View testID={name()} role="button" onPress={() => run(name())}>
            <Text>{name()}</Text>
          </View>
        )}
      </Each>
    </View>
  );
}

mount(StorageFiles);
