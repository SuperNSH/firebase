import { demoOptions, initializeApp } from "nsh-firebase/core";
import { deleteInstallations, getId, getInstallations, getToken } from "nsh-firebase/installations";
import { mountContract, vectorArgs } from "./runner.app";

const NAMES = {
  id: "firebase.installations.getId",
  token: "firebase.installations.getToken",
  delete: "firebase.installations.delete",
};

const installations = getInstallations(initializeApp(demoOptions(), "secondary"));
const { forceRefresh } = vectorArgs<{ forceRefresh?: boolean }>(NAMES.token);

mountContract([
  { name: NAMES.id, run: () => getId(installations) },
  { name: NAMES.token, run: () => getToken(installations, forceRefresh) },
  { name: NAMES.delete, run: () => deleteInstallations(installations) },
]);
