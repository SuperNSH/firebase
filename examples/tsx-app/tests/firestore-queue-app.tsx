import { mount, signal, Text, View } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { doc, firestore, getDoc, increment, onSnapshot, setDoc, updateDoc } from "nsh-firebase/firestore";

const app = initializeApp(demoOptions());
const fs = firestore(app);

const TOKEN_A = "x.eyJzdWIiOiJ1LWEifQ.y";
const TOKEN_B = "x.eyJzdWIiOiJ1LWIifQ.y";

const pause = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

function signIn(token: string): void {
  app.setAuthTokenProvider(async () => token);
  app.notifyAuthTokenChanged(token);
}

const ok = async (work: Promise<unknown>) => {
  await work;
  return "ok";
};

const cases: Record<string, () => Promise<string>> = {
  "offline-write": () => ok(setDoc(doc(fs, "ui-todos/one"), { n: 1 })),
  "two-writes": () => ok(Promise.all([setDoc(doc(fs, "ui-todos/one"), { n: 1 }), setDoc(doc(fs, "ui-todos/one"), { n: 2 })])),
  "lost-increment": () => ok(updateDoc(doc(fs, "ui-n/a"), { n: increment(1) })),
  "per-user": async () => {
    signIn(TOKEN_A);
    void setDoc(doc(fs, "ui-users/for-a"), { n: 1 }).catch(() => undefined);
    await pause(100);
    signIn(TOKEN_B);
    await setDoc(doc(fs, "ui-users/for-b"), { n: 2 });
    await pause(100);
    signIn(TOKEN_A);
    await pause(10);
    await fs.waitForPendingWrites();
    return "ok";
  },
  "old-storage": async () => {
    const snapshot = await getDoc(doc(fs, "ui-old/a"));
    await fs.waitForPendingWrites();
    return `${snapshot.metadata.fromCache} ${snapshot.get("n")}`;
  },
  "listen-offline": () =>
    new Promise<string>((resolve) => {
      const stop = onSnapshot(doc(fs, "ui-old/a"), (snapshot) => {
        if (!snapshot.exists()) return;
        stop();
        resolve(`${snapshot.metadata.fromCache} ${snapshot.get("n")}`);
      });
    }),
};

export function FirestoreQueueApp() {
  const line = signal("ready");

  const run = async (name: string) => {
    try {
      line.set(`${name}: ${await cases[name]!()}`);
    } catch (error) {
      line.set(`${name}: ${error instanceof Error ? error.message : String(error)}`);
    }
  };

  return (
    <View class="flex-1 flex-row flex-wrap gap-1 bg-background p-4">
      <Text testID="state">{line()}</Text>
      {Object.keys(cases).map((name) => (
        <View testID={name} role="button" onPress={() => run(name)} class="bg-primary">
          <Text class="text-primary-foreground">{name}</Text>
        </View>
      ))}
    </View>
  );
}

mount(FirestoreQueueApp);
