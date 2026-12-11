import { FirebaseNative } from "nsh-firebase-native";
import { outcome } from "./call";

export async function files() {
  const path = `${process.dataDir}/probe.bin`;
  return {
    missing: await outcome(() => FirebaseNative.fileSize(`${path}.none`)),
    first: await outcome(() => FirebaseNative.writeFile(path, 0, new Uint8Array([1, 2, 3]))),
    second: await outcome(() => FirebaseNative.writeFile(path, 3, new Uint8Array([4, 5]))),
    gap: await outcome(() => FirebaseNative.writeFile(path, 9, new Uint8Array([6]))),
    size: await outcome(() => FirebaseNative.fileSize(path)),
    read: await outcome(async () => Array.from(await FirebaseNative.readFile(path, 1, 3))),
  };
}
