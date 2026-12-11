import { type Probe } from "./call";

export const firestore: Probe<"firestore"> = {
  "firebase.firestore.getDoc": { path: "probe/none" },
  "firebase.firestore.setDoc": { path: "probe/doc", data: { probe: true }, merge: true },
  "firebase.firestore.addDoc": { collectionPath: "probe", data: { probe: true } },
  "firebase.firestore.deleteDoc": { path: "probe/doc" },
  "firebase.firestore.runQuery": { collectionPath: "probe", limit: 1 },
};
