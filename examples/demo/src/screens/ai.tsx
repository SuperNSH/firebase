import { getAI, getGenerativeModel } from "nsh-firebase/ai";
import { Actions } from "../../components/Actions";
import { demoApp, emulated } from "../firebase";
import { AI_MODEL } from "../project";

export function AIScreen() {
  const ask = async () => {
    if (emulated) return "AI Logic has no emulator: set a project in src/project.ts.";
    const model = getGenerativeModel(getAI(demoApp()), { model: AI_MODEL });
    return (await model.generateContent("Say hello in five words.")).response.text();
  };

  return <Actions id="ai" idle="Nothing asked yet." actions={[{ id: "ask", label: "Say hello", run: ask }]} />;
}
