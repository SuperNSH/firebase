import { exists, readFile, unlink, writeFile } from "fs/promises";
import { mount, signal, Text, View } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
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

const CASES: Record<string, () => Promise<unknown>> = {
  "round-trip": async () => {
    await writeFile(UP, "A".repeat(SIZE));
    const reference = ref(storage, "st/round-trip.css");
    const uploaded = await putFile(reference, UP);
    const download = writeToFile(reference, DOWN);
    const progress: number[] = [];
    download.on("state_changed", ({ bytesTransferred }) => progress.push(bytesTransferred));
    const downloaded = await download;
    const same = (await readFile(DOWN, "utf8")) === "A".repeat(SIZE);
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
