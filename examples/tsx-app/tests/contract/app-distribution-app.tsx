import { demoOptions, initializeApp } from "nsh-firebase/core";
import { getAppDistribution } from "nsh-firebase/app-distribution";
import { appDistributionCases } from "./app-distribution-cases";
import { mountContract } from "./runner.app";

initializeApp(demoOptions());
mountContract(appDistributionCases(getAppDistribution()));
