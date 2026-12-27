import { mount, signal, Text, View } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { connectAuthEmulator, getAuth, signInAnonymously } from "nsh-firebase/auth";
import { addDoc, collection, connectFirestoreEmulator, getFirestore, onSnapshot } from "nsh-firebase/firestore";

const app = initializeApp(demoOptions());
const auth = getAuth(app);
connectAuthEmulator(auth, "http://127.0.0.1:19099");
const db = getFirestore(app);
connectFirestoreEmulator(db, "127.0.0.1", 18080);

const count = signal(0);
const notes = collection(db, "notes");
onSnapshot(notes, (snapshot) => count.set(snapshot.size));

async function addNote() {
  await signInAnonymously(auth);
  await addDoc(notes, { text: "Hello" });
}

function App() {
  return (
    <View class="flex-1 gap-4 p-4">
      <Text>{"Notes: " + count()}</Text>
      <Text role="button" onPress={addNote}>Add note</Text>
    </View>
  );
}

mount(App);
