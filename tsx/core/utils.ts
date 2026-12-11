import { platform } from "nsh";
import { nativeCall } from "./native";
import type { WireCalls } from "./wire.gen";

export type PlayServicesAvailability = WireCalls["firebase.core.playServices"]["reply"];

export const FilePath = {
  DOCUMENT_DIRECTORY: process.dataDir,
} as const;

export async function isRunningInTestLab(): Promise<boolean> {
  if (platform.os !== "android") return true;
  return (await nativeCall("firebase.core.isRunningInTestLab", {})).value;
}

export function playServicesAvailability(): Promise<PlayServicesAvailability> {
  return nativeCall("firebase.core.makePlayServicesAvailable", {});
}

export function makePlayServicesAvailable(): Promise<PlayServicesAvailability> {
  return nativeCall("firebase.core.makePlayServicesAvailable", {});
}
