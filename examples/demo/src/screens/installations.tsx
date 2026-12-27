import { getId, getInstallations } from "nsh-firebase/installations";
import { Actions } from "../../components/Actions";
import { demoApp, emulated } from "../firebase";

export function InstallationsScreen() {
  const read = async () => {
    if (emulated) return "Installations has no emulator: set a project in src/project.ts.";
    return getId(getInstallations(demoApp()));
  };

  return <Actions id="installations" idle="No id read yet." actions={[{ id: "read", label: "Get the id", run: read }]} />;
}
