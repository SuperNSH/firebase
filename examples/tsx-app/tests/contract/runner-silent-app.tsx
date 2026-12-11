import { nativeCall } from "nsh-firebase/core";
import { mountContract } from "./runner.app";

mountContract([
  {
    name: "firebase.core.capabilities",
    run: () => nativeCall("firebase.core.capabilities", {}).catch(() => null),
  },
]);
