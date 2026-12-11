import { mount, signal, Text, View } from "nsh";
import { demoOptions, FirebaseError, initializeApp, toFirebaseError } from "nsh-firebase/core";
import {
  addDoc,
  average,
  Bytes,
  collection,
  connectFirestoreEmulator,
  count,
  doc,
  type DocSnapshot,
  firestore,
  type FirestoreDataConverter,
  GeoPoint,
  getAggregateFromServer,
  getCountFromServer,
  getDoc,
  getDocs,
  getFirestore,
  increment,
  initializeFirestore,
  limitToLast,
  orderBy,
  query,
  queryEqual,
  refEqual,
  runTransaction,
  serverTimestamp,
  setDoc,
  snapshotEqual,
  sum,
  terminate,
  Timestamp,
  updateDoc,
  VectorValue,
  where,
  type WhereOp,
  writeBatch,
} from "nsh-firebase/firestore";

const app = initializeApp(demoOptions());
const other = initializeApp({ apiKey: "demo-nsh-fake-api-key", appId: "1:000000000000:web:other", projectId: "other-nsh" }, "other");
const fs = firestore(app);

function show(snapshot: DocSnapshot): string {
  const data = snapshot.data === null ? "none" : JSON.stringify(snapshot.data);
  return `exists=${snapshot.exists} data=${data}`;
}

const SET_DATA = {
  done: false,
  title: "one",
  count: 3,
  price: 1.5,
  tags: ["a", 2],
  meta: { deep: 1.5, ok: true, note: null },
};

class City {
  constructor(
    readonly name: string,
    readonly people: number,
  ) {}
}

const cityConverter: FirestoreDataConverter<City> = {
  toFirestore: (city) => ({ name: (city as City).name, pop: (city as City).people }),
  fromFirestore: (snapshot) => new City(snapshot.get("name"), snapshot.get("pop")),
};

function kindOf(value: unknown): string {
  if (value === null) return "null";
  if (Array.isArray(value)) return `[${value.map(kindOf).join(",")}]`;
  return typeof value === "object" ? (value as object).constructor.name : typeof value;
}

const ok = async (work: Promise<unknown>) => {
  await work;
  return "ok";
};

const cases: Record<string, () => Promise<string>> = {
  set: () => ok(fs.setDoc("ui-todos/one", SET_DATA)),
  merge: () => ok(fs.setDoc("ui-todos/one", { title: "Merged", meta: { deep: 2 } }, true)),
  "merge-empty": () => ok(fs.setDoc("ui-todos/one", {}, true)),
  get: async () => show(await fs.getDoc("ui-todos/one")),
  missing: async () => show(await fs.getDoc("ui-nowhere/none")),
  "no-database": async () => show(await fs.getDoc("ui-lost/x")),
  add: () => fs.addDoc("ui-todos", { title: "Added" }),
  delete: () => ok(fs.deleteDoc("ui-todos/one")),
  query: async () => {
    const docs = await fs.runQuery({
      collectionPath: "ui-cities",
      where: { field: "state", op: "==", value: "CA" },
      orderBy: [{ field: "pop", direction: "desc" }],
      limit: 2,
    });
    return docs.map((found) => found.id).join(" ");
  },
  "query-plain": async () => `${(await fs.runQuery({ collectionPath: "ui-cities", limit: 5 })).length} docs`,
  "query-in": async () =>
    String(await fs.runQuery({ collectionPath: "ui-cities", where: { field: "state", op: "in", value: "CA" } })),
  "query-bad-op": async () =>
    String(
      await fs.runQuery({ collectionPath: "ui-cities", where: { field: "state", op: "%%%" as WhereOp, value: "CA" } }),
    ),
  denied: async () => show(await fs.getDoc("ui-denied/x")),
  "bad-path": async () => show(await fs.getDoc("ui-todos")),
  typed: async () => {
    const data = (await getDoc(doc(fs, "ui-typed/x"))).data()!;
    return [
      ...Object.entries(data).map(([key, value]) => `${key}:${kindOf(value)}`),
      (data.when as Timestamp).toDate().toISOString(),
      (data.bytes as Bytes).toUint8Array().join(","),
      (data.where as GeoPoint).latitude,
      (data.vector as VectorValue).toArray().join(","),
      data.reference.path,
    ].join(" ");
  },
  "bad-type": async () => String((await getDoc(doc(fs, "ui-typed/x"))).exists()),
  nan: () => ok(fs.setDoc("ui-bad/x", { n: NaN })),
  undefined: () => ok(fs.setDoc("ui-bad/x", { gone: undefined, kept: 1 })),
  "ignore-undefined": () => {
    const lenient = getFirestore(app, "lenient");
    lenient.ignoreUndefinedProperties = true;
    return ok(setDoc(doc(lenient, "ui-bad/x"), { gone: undefined, kept: [undefined, 1] }));
  },
  auth: async () => {
    fs.setAuthToken("tok-1");
    const snapshot = await firestore(app).getDoc("ui-auth/a");
    fs.setAuthToken(null);
    return show(snapshot);
  },
  "auth-provider": async () => {
    app.setAuthTokenProvider(async (forced) => (forced ? "fresh" : "stale"));
    app.setAppCheckTokenProvider(async () => "checked");
    try {
      return show(await fs.getDoc("ui-auth/a"));
    } finally {
      app.setAuthTokenProvider(null);
      app.setAppCheckTokenProvider(null);
    }
  },
  "bad-json": async () => show(await fs.getDoc("ui-badjson/x")),
  snapshot: async () => {
    const reference = doc(fs, "ui-cities/LA");
    const [snapshot, again] = [await getDoc(reference), await getDoc(doc(fs, "ui-cities", "LA"))];
    return [
      snapshot.id,
      snapshot.ref.path,
      snapshot.exists(),
      snapshot.get("at.name"),
      snapshot.get("at.gone"),
      snapshot.updateTime?.nanoseconds,
      snapshot.metadata.fromCache,
      refEqual(reference, snapshot.ref),
      snapshotEqual(snapshot, again),
      reference.parent.path,
      reference.parent.parent,
      reference.collection("b").parent?.id,
    ].join(" ");
  },
  absent: async () => {
    const snapshot = await getDoc(doc(fs, "ui-cities/Atlantis"));
    return `${snapshot.exists()} ${snapshot.data()}`;
  },
  "named-database": async () => {
    const named = getFirestore(other, "eu data");
    const { restBase } = named;
    connectFirestoreEmulator(named, "127.0.0.1", 18081);
    return `${restBase} ${(await getDoc(doc(named, "c/d"))).exists()}`;
  },
  settings: async () => {
    const configured = initializeFirestore(other, { host: "127.0.0.1:18082", ssl: false }, "settings");
    return String((await getDoc(doc(configured, "c/d"))).exists());
  },
  "bad-settings": async () => String(initializeFirestore(app, { cacheSizeBytes: 1 }, "small")),
  update: () => ok(updateDoc(doc(fs, "ui-cities/LA"), "at.name", "x", "seen", serverTimestamp())),
  batch: () =>
    ok(
      writeBatch(fs)
        .set(doc(fs, "ui-cities/A"), { n: 1 })
        .update(doc(fs, "ui-cities/B"), { n: increment(2) })
        .delete(doc(fs, "ui-cities/C"))
        .commit(),
    ),
  "batch-twice": async () => {
    const batch = writeBatch(fs);
    await batch.commit();
    return ok(batch.commit());
  },
  "batch-foreign": async () => String(writeBatch(fs).delete(doc(getFirestore(other), "c/d"))),
  "last-cities": async () => {
    const source = query(collection(fs, "ui-cities"), where("pop", ">", 1), orderBy("pop"), limitToLast(2));
    const snapshot = await getDocs(source);
    const ids: string[] = [];
    snapshot.forEach((found) => ids.push(found.ref.path));
    const changes = snapshot.docChanges().map((change) => `${change.type}:${change.oldIndex}:${change.newIndex}`);
    const same = query(collection(fs, "ui-cities"), where("pop", ">", 1), orderBy("pop"), limitToLast(2));
    return [...ids, snapshot.size, snapshot.empty, ...changes, queryEqual(source, same), queryEqual(source, query(same, where("a", "==", 1)))].join(" ");
  },
  converted: async () => {
    const cities = collection(fs, "ui-cities").withConverter(cityConverter);
    const found = (await getDocs(cities)).docs.map((snapshot) => snapshot.data());
    const added = await addDoc(cities, new City("New", 7));
    const isCity = found.every((city) => city instanceof City);
    return `${found.map((city) => city.name).join(",")} ${isCity} ${added.id.length} ${added.parent.path}`;
  },
  aggregate: async () => {
    const cities = collection(fs, "ui-cities/LA/parts");
    const all = await getAggregateFromServer(cities, { people: sum("pop"), mean: average("pop"), many: count() });
    return JSON.stringify(all.data());
  },
  count: async () => String((await getCountFromServer(collection(fs, "ui-cities"))).data().count),
  transaction: async () => {
    let attempts = 0;
    const result = await runTransaction(fs, async (transaction) => {
      attempts += 1;
      const reference = doc(fs, "ui-cities/LA");
      const snapshot = await transaction.get(reference);
      transaction.update(reference, { pop: snapshot.get("pop") + 1 });
      return snapshot.get("pop") as number;
    });
    return `${result} after ${attempts}`;
  },
  "transaction-once": () =>
    ok(runTransaction(fs, async (transaction) => transaction.delete(doc(fs, "ui-cities/LA")), { maxAttempts: 1 })),
  "transaction-throws": () => ok(runTransaction(fs, async () => Promise.reject(new Error("mine")))),
  "transaction-slow": () => ok(runTransaction(fs, () => new Promise(() => {}), { timeout: 2000 })),
  "transaction-late": async () => {
    let attempts = 0;
    const again = async () => {
      attempts += 1;
      throw new FirebaseError("firestore/aborted", "again");
    };
    const code = await runTransaction(fs, again, { timeout: 400 }).catch((error) => toFirebaseError(error).code);
    await new Promise((resolve) => setTimeout(resolve, 3000));
    return `${code} ${attempts}`;
  },
  "transaction-order": () =>
    ok(
      runTransaction(fs, async (transaction) => {
        transaction.delete(doc(fs, "ui-cities/LA"));
        await transaction.get(doc(fs, "ui-cities/LA"));
      }),
    ),
  terminated: async () => {
    const closing = getFirestore(app, "closing");
    await terminate(closing);
    const reopened = getFirestore(app, "closing") !== closing;
    return `${reopened} ${await getDoc(doc(closing, "a/b")).catch((error) => toFirebaseError(error).code)}`;
  },
};

export function FirestoreExerciseApp() {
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

mount(FirestoreExerciseApp);
