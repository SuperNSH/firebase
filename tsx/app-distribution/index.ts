import { getApp, knownCapabilities, nativeCall, type FirebaseApp, type WireCalls } from "../core";

export { SDK_VERSION } from "../core";

type WireRelease = NonNullable<WireCalls["firebase.appDistribution.checkForUpdate"]["reply"]["release"]>;

export interface AppDistributionRelease extends Omit<WireRelease, "releaseNotes"> {
  releaseNotes: string | null;
}

export class AppDistribution {
  constructor(readonly app: FirebaseApp) {}

  isSupported(): boolean {
    return knownCapabilities()?.products.includes("appDistribution") ?? false;
  }

  async isTesterSignedIn(): Promise<boolean> {
    return (await nativeCall("firebase.appDistribution.isTesterSignedIn", {})).signedIn;
  }

  async signInTester(): Promise<void> {
    await nativeCall("firebase.appDistribution.signInTester", {});
  }

  async signOutTester(): Promise<void> {
    await nativeCall("firebase.appDistribution.signOutTester", {});
  }

  async checkForUpdate(): Promise<AppDistributionRelease | null> {
    const { release } = await nativeCall("firebase.appDistribution.checkForUpdate", {});
    return release ? { ...release, releaseNotes: release.releaseNotes ?? null } : null;
  }

  async updateIfNewReleaseAvailable(): Promise<void> {
    await nativeCall("firebase.appDistribution.updateIfNewReleaseAvailable", {});
  }
}

export function getAppDistribution(app: FirebaseApp = getApp()): AppDistribution {
  return new AppDistribution(app);
}

export function isTesterSignedIn(appDistribution: AppDistribution): Promise<boolean> {
  return appDistribution.isTesterSignedIn();
}

export function signInTester(appDistribution: AppDistribution): Promise<void> {
  return appDistribution.signInTester();
}

export function signOutTester(appDistribution: AppDistribution): Promise<void> {
  return appDistribution.signOutTester();
}

export function checkForUpdate(appDistribution: AppDistribution): Promise<AppDistributionRelease | null> {
  return appDistribution.checkForUpdate();
}

export function updateIfNewReleaseAvailable(appDistribution: AppDistribution): Promise<void> {
  return appDistribution.updateIfNewReleaseAvailable();
}
