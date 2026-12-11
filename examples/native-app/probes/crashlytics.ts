import { interactive, type Probe } from "./call";

export const crashlytics: Probe<"crashlytics"> = {
  "firebase.crashlytics.log": { message: "probe" },
  "firebase.crashlytics.setUserId": { id: "probe" },
  "firebase.crashlytics.setCustomKey": { key: "probe", value: true },
  "firebase.crashlytics.sendUnsentReports": {},
  "firebase.crashlytics.didCrashDuringPreviousExecution": {},
  "firebase.crashlytics.recordError": { message: "probe", name: "Probe" },
  "firebase.crashlytics.crash": interactive,
  "firebase.crashlytics.setCollectionEnabled": { enabled: true },
  "firebase.crashlytics.isCollectionEnabled": {},
  "firebase.crashlytics.checkForUnsentReports": {},
  "firebase.crashlytics.deleteUnsentReports": {},
};
