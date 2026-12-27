import { addDoc, collection, getDocs, getFirestore } from "nsh-firebase/firestore";
import { Actions } from "../../components/Actions";
import { demoApp } from "../firebase";

export function FirestoreScreen() {
  const notes = () => collection(getFirestore(demoApp()), "demo-notes");
  const add = async () => {
    await addDoc(notes(), { at: Date.now() });
    return `${(await getDocs(notes())).size} notes`;
  };

  return <Actions id="firestore" idle="Nothing read yet." actions={[{ id: "add", label: "Add a note", run: add }]} />;
}
