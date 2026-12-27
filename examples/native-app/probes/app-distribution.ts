import { interactive, type Probe } from "./call";

export const appDistribution: Probe<"appDistribution"> = {
  "firebase.appDistribution.isTesterSignedIn": {},
  "firebase.appDistribution.signInTester": interactive,
  "firebase.appDistribution.signOutTester": {},
  "firebase.appDistribution.checkForUpdate": {},
  "firebase.appDistribution.updateIfNewReleaseAvailable": interactive,
};
