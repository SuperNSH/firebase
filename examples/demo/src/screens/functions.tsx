import { getFunctions, httpsCallable } from "nsh-firebase/functions";
import { Actions } from "../../components/Actions";
import { demoApp } from "../firebase";

export function FunctionsScreen() {
  const add = async () => {
    const call = httpsCallable<{ a: number; b: number }, { sum: number }>(getFunctions(demoApp()), "add");
    return `2 + 3 = ${(await call({ a: 2, b: 3 })).data.sum}`;
  };

  return <Actions id="functions" idle="Not called yet." actions={[{ id: "call", label: "Call add", run: add }]} />;
}
