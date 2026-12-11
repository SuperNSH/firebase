import { mount, signal, Text, View } from "nsh";
import { demoOptions, initializeApp, toFirebaseError } from "nsh-firebase/core";
import {
  collection,
  deleteDoc,
  disableNetwork,
  doc,
  enableNetwork,
  getDoc,
  getFirestore,
  getListenStats,
  onSnapshot,
  type QuerySnapshot,
  setDoc,
  updateDoc,
  waitForPendingWrites,
} from "nsh-firebase/firestore";

const run = `tsx-${Date.now()}`;
const client = (name: string) => getFirestore(initializeApp(demoOptions(), name));
const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

async function until(check: () => boolean): Promise<void> {
  for (let tries = 0; tries < 300; tries++) {
    if (check()) return;
    await sleep(50);
  }
  throw Object.assign(new Error("the listener never heard it"), { code: "test/silent" });
}

function recorder(seen: string[]) {
  return (snapshot: QuerySnapshot) => {
    seen.push("snapshot");
    for (const change of snapshot.docChanges()) seen.push(`${change.type}:${change.doc.id}`);
  };
}

const changesOf = (seen: string[], id: string) =>
  seen
    .filter((entry) => entry.endsWith(`:${id}`))
    .map((entry) => entry.split(":")[0])
    .join(",");

const cases: Record<string, () => Promise<string>> = {
  "two-clients": async () => {
    const [a, b] = [client("live-a"), client("live-b")];
    const [seenA, seenB]: string[][] = [[], []];
    const stopA = onSnapshot(collection(a, "sandbox-live", run, "two"), recorder(seenA));
    const stopB = onSnapshot(collection(b, "sandbox-live", run, "two"), recorder(seenB));
    await until(() => seenA.includes("snapshot") && seenB.includes("snapshot"));
    const x = doc(a, "sandbox-live", run, "two", "x");
    await setDoc(x, { n: 1 });
    await until(() => seenB.includes("added:x"));
    await updateDoc(x, { n: 2 });
    await until(() => seenB.includes("modified:x"));
    await setDoc(doc(b, "sandbox-live", run, "two", "y"), { n: 1 });
    await until(() => seenA.includes("added:y"));
    await deleteDoc(x);
    await until(() => seenB.includes("removed:x"));
    stopA();
    stopB();
    return `x:${changesOf(seenB, "x")} y:${changesOf(seenA, "y")}`;
  },
  offline: async () => {
    const c = client("live-c");
    const target = doc(c, "sandbox-live", run, "offline", "one");
    const metas: string[] = [];
    const stop = onSnapshot(target, { includeMetadataChanges: true }, (snapshot) => {
      const value = snapshot.exists() ? String(snapshot.get("n")) : "none";
      const { hasPendingWrites, fromCache } = snapshot.metadata;
      metas.push(`${value}/${hasPendingWrites ? "p" : "s"}/${fromCache ? "c" : "n"}`);
    });
    await until(() => metas.length > 0);
    await disableNetwork(c);
    const writing = setDoc(target, { n: 1 });
    await until(() => metas.includes("1/p/c"));
    let settled = false;
    const pending = waitForPendingWrites(c).then(() => {
      settled = true;
    });
    await sleep(300);
    const waitedOffline = settled;
    await enableNetwork(c);
    await writing;
    await pending;
    await until(() => metas.includes("1/s/n"));
    stop();
    const server = (await getDoc(target)).get("n");
    return `${waitedOffline} ${metas.includes("1/p/c")} ${metas[metas.length - 1]} ${server}`;
  },
  unsubscribe: async () => {
    const d = client("live-d");
    const place = collection(d, "sandbox-live", run, "quiet");
    let calls = 0;
    const stop = onSnapshot(place, () => {
      calls += 1;
    });
    await until(() => calls > 0);
    const during = getListenStats(d);
    stop();
    await setDoc(doc(place, "z"), { n: 1 });
    await sleep(1_500);
    const after = getListenStats(d);
    const left = [after.listeners, after.targets, after.documents, after.pendingWrites, after.connected];
    return `${calls} ${during.listeners}/${during.connected} ${left.join("/")}`;
  },
};

export function FirestoreLiveApp() {
  const line = signal("ready");

  const start = async (name: string) => {
    try {
      line.set(`${name}: ${await cases[name]!()}`);
    } catch (error) {
      line.set(`${name}: ${toFirebaseError(error).code}`);
    }
  };

  return (
    <View class="flex-1 gap-2 bg-background p-4">
      <Text testID="state">{line()}</Text>
      {Object.keys(cases).map((name) => (
        <View testID={name} role="button" onPress={() => start(name)} class="bg-primary">
          <Text class="text-primary-foreground">{name}</Text>
        </View>
      ))}
    </View>
  );
}

mount(FirestoreLiveApp);
