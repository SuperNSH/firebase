import { mount, signal, Text, View } from "nsh";
import { demoOptions, type FirebaseApp, initializeApp, toFirebaseError } from "nsh-firebase/core";
import {
  addDoc,
  and,
  arrayRemove,
  arrayUnion,
  average,
  Bytes,
  collection,
  collectionGroup,
  connectFirestoreEmulator,
  count,
  deleteDoc,
  deleteField,
  doc,
  documentId,
  endAt,
  firestore,
  GeoPoint,
  getAggregateFromServer,
  getCountFromServer,
  getDoc,
  getDocs,
  getFirestore,
  increment,
  limit,
  limitToLast,
  or,
  orderBy,
  type Query,
  query,
  runTransaction,
  serverTimestamp,
  setDoc,
  startAfter,
  startAt,
  sum,
  Timestamp,
  updateDoc,
  vector,
  VectorValue,
  where,
  writeBatch,
} from "nsh-firebase/firestore";

const app = initializeApp(demoOptions());
const fs = firestore(app);
const run = `tsx-${Date.now()}`;
const root = doc(fs, "sandbox-fs", run);
const cities = collection(root, "cities");
const ids = async (source: Query<any, any>) => (await getDocs(source)).docs.map((found) => found.id).join(",");

async function seed(): Promise<void> {
  const batch = writeBatch(fs);
  const towns: [string, string, number, string[]][] = [
    ["LA", "CA", 400, ["sea", "sun"]],
    ["SF", "CA", 100, ["sea"]],
    ["NY", "NY", 800, ["sea", "cold"]],
    ["DC", "DC", 60, []],
  ];
  for (const [id, state, pop, tags] of towns) batch.set(doc(cities, id), { state, pop, tags, run });
  batch.set(doc(cities, "SF", "sandbox-landmarks", "GG"), { run, kind: "bridge" });
  batch.set(doc(cities, "LA", "sandbox-landmarks", "HW"), { run, kind: "sign" });
  await batch.commit();
}

const cases: Record<string, () => Promise<string>> = {
  path: async () => {
    const path = `${root.path}/legacy/one`;
    await fs.setDoc(path, { n: 1 });
    const before = await fs.getDoc(path);
    await fs.addDoc(`${root.path}/legacy`, { n: 2 });
    const found = await fs.runQuery({ collectionPath: `${root.path}/legacy`, where: { field: "n", op: "==", value: 1 } });
    await fs.deleteDoc(path);
    const after = await fs.getDoc(path);
    return `${before.data?.n} ${found.map(({ id }) => id)} ${after.exists}`;
  },
  types: async () => {
    const target = doc(root, "values", "all");
    const when = new Timestamp(1_767_225_600, 123_456_000);
    await setDoc(target, {
      nothing: null,
      flag: true,
      whole: 42,
      real: 1.5,
      nan: NaN,
      huge: Infinity,
      when,
      text: "Zoë",
      bytes: Bytes.fromBase64String("AAEC/w=="),
      reference: root,
      point: new GeoPoint(-12.25, 130.5),
      list: [1, "two", { three: 3 }],
      "odd key": { "deep.key": { on: false } },
      vector: vector([0.5, -1.25]),
      at: serverTimestamp(),
    });
    const snapshot = await getDoc(target);
    const data = snapshot.data()!;
    const right = [
      data.nothing === null,
      data.flag === true,
      data.whole === 42,
      data.real === 1.5,
      Number.isNaN(data.nan),
      data.huge === Infinity,
      (data.when as Timestamp).isEqual(when),
      data.text === "Zoë",
      (data.bytes as Bytes).toBase64() === "AAEC/w==",
      data.reference.path === root.path,
      (data.point as GeoPoint).isEqual(new GeoPoint(-12.25, 130.5)),
      JSON.stringify(data.list) === '[1,"two",{"three":3}]',
      data["odd key"]["deep.key"].on === false,
      (data.vector as VectorValue).isEqual(vector([0.5, -1.25])),
      Math.abs((data.at as Timestamp).toMillis() - Date.now()) < 60_000,
      snapshot.updateTime !== null,
    ];
    return right.map((good) => (good ? "y" : "n")).join("");
  },
  update: async () => {
    const target = doc(root, "values", "changed");
    await setDoc(target, { n: 1, tags: ["a", "b"], gone: 1, map: { keep: 1, change: 1 } });
    await updateDoc(target, { n: increment(4), tags: arrayUnion("c"), gone: deleteField(), "map.change": 2 });
    await updateDoc(target, { tags: arrayRemove("a") });
    await setDoc(target, { map: { merged: 3 } }, { merge: true });
    await setDoc(target, { n: 6, ignored: true }, { mergeFields: ["n"] });
    const data = (await getDoc(target)).data()!;
    return [data.n, data.tags, "gone" in data, data.map.keep, data.map.change, data.map.merged, "ignored" in data].join(" ");
  },
  "update-missing": async () => {
    await updateDoc(doc(root, "values", "nowhere"), { n: 1 });
    return "updated";
  },
  add: async () => {
    const added = await addDoc(collection(root, "added"), { n: 1 });
    const before = (await getDoc(added)).exists();
    await deleteDoc(added);
    return `${before} ${(await getDoc(added)).exists()}`;
  },
  composite: async () => {
    await seed();
    return [
      await ids(query(cities, where("state", "==", "CA"), where("pop", ">", 200))),
      await ids(query(cities, or(where("state", "==", "NY"), and(where("state", "==", "CA"), where("pop", "<", 200))), orderBy("pop"))),
      await ids(query(cities, where("state", "in", ["NY", "DC"]), orderBy("pop", "desc"))),
      await ids(query(cities, where("state", "not-in", ["NY", "DC"]), orderBy("state"), orderBy("pop"))),
      await ids(query(cities, where("tags", "array-contains", "sun"))),
      await ids(query(cities, where("tags", "array-contains-any", ["sun", "cold"]), orderBy("pop"))),
      await ids(query(cities, where(documentId(), ">", "LA"))),
    ].join(" | ");
  },
  cursors: async () => {
    await seed();
    const byPop = query(cities, orderBy("pop"));
    const second = (await getDocs(query(byPop, limit(2)))).docs[1]!;
    return [
      await ids(query(byPop, limit(2))),
      await ids(query(byPop, limitToLast(2))),
      await ids(query(byPop, startAt(100), endAt(400))),
      await ids(query(byPop, startAfter(second))),
      await ids(query(byPop, startAfter(second), limitToLast(1))),
    ].join(" | ");
  },
  group: async () => {
    await seed();
    const landmarks = query(collectionGroup(fs, "sandbox-landmarks"), where("run", "==", run));
    return (await getDocs(landmarks)).docs.map((found) => found.ref.path.split("/").slice(3).join("/")).sort().join(" ");
  },
  aggregate: async () => {
    await seed();
    const { data } = await getAggregateFromServer(cities, { all: count(), people: sum("pop"), mean: average("pop") }).then(
      (snapshot) => ({ data: snapshot.data() }),
    );
    const some = (await getCountFromServer(query(cities, where("state", "==", "CA")))).data().count;
    return `${data.all} ${data.people} ${data.mean} ${some}`;
  },
  batch: async () => {
    const target = doc(root, "batch", "one");
    const failed = await writeBatch(fs)
      .set(target, { n: 1 })
      .update(doc(root, "batch", "missing"), { n: 1 })
      .commit()
      .then(() => "committed")
      .catch((error) => toFirebaseError(error).code);
    const undone = (await getDoc(target)).exists();
    await writeBatch(fs).set(target, { n: 1 }).update(target, { n: increment(1) }).commit();
    return `${failed} ${undone} ${(await getDoc(target)).get("n")}`;
  },
  contended: async () => {
    const target = doc(root, "race", "one");
    const watched = doc(root, "race", "watched");
    await setDoc(target, { n: 1 });
    await setDoc(watched, { n: 1 });
    let attempts = 0;
    const result = await runTransaction(fs, async (transaction) => {
      attempts += 1;
      const value = (await transaction.get(target)).get("n") + (await transaction.get(watched)).get("n");
      if (attempts === 1) await updateDoc(watched, { n: 10 });
      transaction.update(target, { n: value });
      return value;
    });
    return `${result} ${attempts} ${(await getDoc(target)).get("n")}`;
  },
  race: async () => {
    const target = doc(root, "race", "three");
    const add = () =>
      runTransaction(
        fs,
        async (transaction) => {
          const snapshot = await transaction.get(target);
          transaction.set(target, { n: snapshot.exists() ? snapshot.get("n") + 1 : 1 });
        },
        { maxAttempts: 10 },
      );
    await Promise.all([add(), add(), add()]);
    return String((await getDoc(target)).get("n"));
  },
  denied: async () => String((await getDoc(doc(fs, "private-fs/amy"))).exists()),
  "mock-user": async () => {
    const amy: FirebaseApp = initializeApp(demoOptions(), "amy");
    const mine = getFirestore(amy);
    connectFirestoreEmulator(mine, "127.0.0.1", 18080, { mockUserToken: { sub: "amy" } });
    await setDoc(doc(mine, "private-fs/amy"), { run });
    const own = (await getDoc(doc(mine, "private-fs/amy"))).get("run") === run;
    const other = await getDoc(doc(mine, "private-fs/bob")).catch((error) => toFirebaseError(error).code);
    return `${own} ${other}`;
  },
};

export function FirestoreSandboxApp() {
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

mount(FirestoreSandboxApp);
