import { demoOptions, FirebaseError, initializeApp } from "nsh-firebase/core";
import { getStorage, ref } from "nsh-firebase/storage";
import { mountContract, vectorArgs } from "./runner.app";

const NAME = "firebase.storage.copyUri";

const storage = getStorage(initializeApp(demoOptions()));

mountContract([
  {
    name: NAME,
    run: () =>
      ref(storage, "copy.bin")
        .putFile(vectorArgs<{ uri: string }>(NAME).uri)
        .result.catch((error) => {
          const copied = error instanceof FirebaseError && error.code === "core/access-denied";
          if (!copied) throw error;
        }),
  },
]);
