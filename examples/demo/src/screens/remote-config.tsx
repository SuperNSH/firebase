import { fetchAndActivate, getRemoteConfig, getString } from "nsh-firebase/remote-config";
import { Actions } from "../../components/Actions";
import { demoApp, emulated } from "../firebase";

export function RemoteConfigScreen() {
  const config = getRemoteConfig(demoApp());
  config.defaultConfig = { greeting: "Hello from the defaults" };
  const fetch = async () => {
    if (emulated) return "Remote Config has no emulator: set a project in src/project.ts.";
    await fetchAndActivate(config);
    return getString(config, "greeting");
  };

  return (
    <Actions id="remoteconfig" idle={getString(config, "greeting")} actions={[{ id: "fetch", label: "Fetch", run: fetch }]} />
  );
}
