import { demoOptions, initializeApp } from "nsh-firebase/core";
import {
  checkForUnsentReports,
  crash,
  deleteUnsentReports,
  didCrashOnPreviousExecution,
  getCrashlytics,
  isCrashlyticsCollectionEnabled,
  log,
  recordError,
  sendUnsentReports,
  setAttribute,
  setAttributes,
  setCrashlyticsCollectionEnabled,
  setUserId,
} from "nsh-firebase/crashlytics";
import { mountContract } from "./runner.app";

initializeApp(demoOptions());
const crashlytics = getCrashlytics();

mountContract([
  { name: "firebase.crashlytics.log", run: () => log(crashlytics, "sample message") },
  { name: "firebase.crashlytics.setUserId", run: () => setUserId(crashlytics, "id-1") },
  { name: "firebase.crashlytics.setCustomKey", run: () => setAttribute(crashlytics, "greeting", "hard") },
  { name: "firebase.crashlytics.setCustomKey", run: () => setAttributes(crashlytics, { greeting: "hard" }) },
  {
    name: "firebase.crashlytics.recordError",
    run: () =>
      recordError(
        crashlytics,
        {
          code: 41,
          message: "sample message",
          stack: "stack",
          frames: [{ file: "file", line: 3, column: 3, method: "GET" }],
        },
        { name: "sample", fatal: true, reason: "reason", information: ["information"] },
      ),
  },
  {
    name: "firebase.crashlytics.recordError",
    vector: 1,
    run: () => recordError(crashlytics, { message: "sample message" }),
  },
  { name: "firebase.crashlytics.crash", run: () => crash(crashlytics) },
  {
    name: "firebase.crashlytics.setCollectionEnabled",
    run: () => setCrashlyticsCollectionEnabled(crashlytics, true),
  },
  { name: "firebase.crashlytics.isCollectionEnabled", run: () => isCrashlyticsCollectionEnabled(crashlytics) },
  { name: "firebase.crashlytics.checkForUnsentReports", run: () => checkForUnsentReports(crashlytics) },
  { name: "firebase.crashlytics.deleteUnsentReports", run: () => deleteUnsentReports(crashlytics) },
  { name: "firebase.crashlytics.sendUnsentReports", run: () => sendUnsentReports(crashlytics) },
  {
    name: "firebase.crashlytics.didCrashDuringPreviousExecution",
    run: () => didCrashOnPreviousExecution(crashlytics),
  },
]);
