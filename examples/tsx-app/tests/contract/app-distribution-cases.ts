import type { ContractCase } from "./runner.app";
import type { AppDistribution } from "nsh-firebase/app-distribution";

const NAME = "firebase.appDistribution.";

export function appDistributionCases(distribution: AppDistribution): ContractCase[] {
  return [
    { name: `${NAME}isTesterSignedIn`, run: () => distribution.isTesterSignedIn() },
    { name: `${NAME}signInTester`, run: () => distribution.signInTester() },
    { name: `${NAME}signOutTester`, run: () => distribution.signOutTester() },
    { name: `${NAME}checkForUpdate`, run: () => distribution.checkForUpdate() },
    { name: `${NAME}updateIfNewReleaseAvailable`, run: () => distribution.updateIfNewReleaseAvailable() },
  ];
}
