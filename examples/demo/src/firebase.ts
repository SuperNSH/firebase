import { demoOptions, initializeApp, type FirebaseApp } from "nsh-firebase/core";
import { Auth } from "nsh-firebase/auth";
import { Database } from "nsh-firebase/database";
import { FirebaseStorage } from "nsh-firebase/storage";
import { Messaging } from "nsh-firebase/messaging";
import { connectDataConnectEmulator, getDataConnect, type FirebaseDataConnect } from "nsh-firebase/data-connect";
import { PROJECT } from "./project";

export const emulated = PROJECT === null;

const EMULATORS = [
  ["auth", 19099],
  ["database", 19000],
  ["storage", 19199],
  ["firestore", 18080],
  ["functions", 15001],
] as const;

let app: FirebaseApp | null = null;

export function demoApp(): FirebaseApp {
  if (!app) {
    app = initializeApp(PROJECT ?? demoOptions());
    if (emulated) {
      for (const [service, port] of EMULATORS) app.connectEmulator(service, { host: "127.0.0.1", port });
    }
  }
  return app;
}

let dataConnect: FirebaseDataConnect | null = null;

export function demoDataConnect(): FirebaseDataConnect {
  if (!dataConnect) {
    dataConnect = getDataConnect({ connector: "movies", location: "us-west2", service: "nsh" }, demoApp());
    if (emulated) connectDataConnectEmulator(dataConnect, "127.0.0.1", 19399);
  }
  return dataConnect;
}

let auth: Auth | null = null;

export function demoAuth(): Auth {
  if (!auth) auth = new Auth(demoApp());
  return auth;
}

let database: Database | null = null;

export function demoDatabase(): Database {
  if (!database) database = new Database(demoApp());
  return database;
}

let storage: FirebaseStorage | null = null;

export function demoStorage(): FirebaseStorage {
  if (!storage) storage = new FirebaseStorage(demoApp());
  return storage;
}

export function demoMessaging(): Messaging {
  return new Messaging(demoApp().tier);
}
