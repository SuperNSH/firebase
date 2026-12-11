import {
  demoOptions,
  initializeApp,
  isRunningInTestLab,
  makePlayServicesAvailable,
  nativeCall,
  playServicesAvailability,
} from "nsh-firebase/core";
import { mountContract, vectorArgs } from "./runner.app";

const app = initializeApp(demoOptions(), "secondary");

const COLLECTION = "firebase.core.setAutomaticDataCollectionEnabled";

mountContract([
  { name: "firebase.core.capabilities", run: () => nativeCall("firebase.core.capabilities", {}) },
  {
    name: "firebase.core.configure",
    run: () => nativeCall("firebase.core.configure", vectorArgs("firebase.core.configure")),
  },
  {
    name: COLLECTION,
    fireAndForget: true,
    run: async () => {
      app.automaticDataCollectionEnabled = true;
      await nativeCall("firebase.core.capabilities", {});
    },
  },
  { name: "firebase.core.playServices", run: playServicesAvailability },
  { name: "firebase.core.makePlayServicesAvailable", run: makePlayServicesAvailable },
  { name: "firebase.core.isRunningInTestLab", run: isRunningInTestLab },
]);
