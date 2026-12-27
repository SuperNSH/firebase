---
title: Live note counter
summary: Sign in anonymously, add a note and watch the count update, on the emulator.
---

Start the emulator with `bun run emulator:start` in the clone (it needs Java, see the [overview](/firebase/latest/docs/overview/)). If your `nsh.json` has a `capabilities` block, add `127.0.0.1` and `10.0.2.2` under `capabilities.network.hosts`.

```tsx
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
```

The repository has a larger [demo](https://github.com/SuperNSH/firebase/blob/master/examples/demo/App.tsx) with screens for Auth, Database, Storage, Messaging, Analytics and Performance, and a [Rust app](https://github.com/SuperNSH/firebase/blob/master/examples/rust-app/src/firebase.rs).
