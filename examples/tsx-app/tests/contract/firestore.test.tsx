import { describe, expect, test } from "nsh/test";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { initializeFirestore, setIndexConfiguration } from "nsh-firebase/firestore";
import { CALL_VECTORS } from "./runner.vectors.gen";

describe("the firestore contract", () => {
  test("firestore routes purely with only legacy host-only wire entries", async () => {
    expect(Object.keys(CALL_VECTORS).filter((name) => name.startsWith("firebase.firestore.")).sort()).toEqual([
      "firebase.firestore.addDoc",
      "firebase.firestore.deleteDoc",
      "firebase.firestore.getDoc",
      "firebase.firestore.runQuery",
      "firebase.firestore.setDoc",
    ]);
    const app = initializeApp(demoOptions(), "firestore-contract");
    const db = initializeFirestore(app, { persistence: false });
    await setIndexConfiguration(db, { indexes: [] });
  });
});
