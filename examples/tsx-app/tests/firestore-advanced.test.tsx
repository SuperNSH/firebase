import { demoOptions, FirebaseApp } from "nsh-firebase/core";
import {
  applyBundle,
  clearPersistence,
  deleteAllPersistentCacheIndexes,
  disableNetwork,
  disablePersistentCacheIndexAutoCreation,
  doc,
  enablePersistentCacheIndexAutoCreation,
  Firestore,
  getDoc,
  getDocFromCache,
  getDocs,
  getDocsFromCache,
  getPersistentCacheIndexManager,
  loadBundle,
  LocalCache,
  namedQuery,
  parseIndexConfiguration,
  PipelineSnapshot,
  pipelines,
  setDoc,
  setIndexConfiguration,
  terminate,
  vector,
  where,
  query,
  orderBy,
  collection,
  limit,
  limitToLast,
  startAt,
  collectionGroup,
  type LiveDoc,
  type LoadBundleTaskProgress,
  type Pipeline,
} from "nsh-firebase/firestore";
import { describe, expect, test } from "nsh/test";
import bundles from "../../../contract/engine-vectors/firestore/bundles.json";
import cache from "../../../contract/engine-vectors/firestore/cache.json";
import indexes from "../../../contract/engine-vectors/firestore/indexes.json";
import pipelineVectors from "../../../contract/engine-vectors/firestore/pipelines.json";

type Wire = Record<string, any>;

const DATABASE = "projects/demo-nsh/databases/(default)";
const app = new FirebaseApp("firestore-advanced", demoOptions());

function memoryFirestore(): Firestore {
  const firestore = new Firestore(app);
  firestore.configure({ persistence: false });
  return firestore;
}

async function codeOf(work: () => unknown): Promise<string> {
  try {
    await work();
    return "none";
  } catch (error) {
    return (error as { code?: string }).code ?? String(error);
  }
}

function liveDoc(spec: Wire): LiveDoc | null {
  if (spec.missing) return null;
  return { path: spec.path, fields: spec.fields ?? {}, createTime: spec.createTime ?? null, updateTime: spec.updateTime ?? null };
}

function lookupOf(store: LocalCache, path: string, spec: Wire): Wire {
  const found = store.lookup(path);
  if (spec.unknown) return { path, unknown: found === undefined };
  if (spec.missing) return { path, missing: found === null };
  const shown: Wire = { path, fields: found?.fields };
  if ("updateTime" in spec) shown.updateTime = found?.updateTime;
  return shown;
}

function wantedLookup(path: string, spec: Wire): Wire {
  if (spec.unknown) return { path, unknown: true };
  if (spec.missing) return { path, missing: true };
  return "updateTime" in spec ? { path, fields: spec.fields, updateTime: spec.updateTime } : { path, fields: spec.fields };
}

describe("the Firestore cache", () => {
  test("remembers reads, writes and queries as the shared vectors say", () => {
    for (const spec of cache.cases as Wire[]) {
      let store = new LocalCache(DATABASE, spec.limit);
      for (const step of spec.steps as Wire[]) {
        if (step.remember) store.remember(step.remember.path, liveDoc(step.remember));
        if (step.lookup) expect({ name: spec.name, ...lookupOf(store, step.lookup, step) }).toEqual({ name: spec.name, ...wantedLookup(step.lookup, step) });
        if (step.query) {
          const paths = store.query(step.query).docs.map((found) => found.path);
          expect({ name: spec.name, paths }).toEqual({ name: spec.name, paths: step.paths });
        }
        if (step.acknowledge) store.acknowledge(step.acknowledge.writes, step.acknowledge.commitTime);
        if (step.addPending) store.addPending(step.addPending.id, step.addPending.writes);
        if (step.removePending !== undefined) store.removePending(step.removePending);
        if (step.pendingWrites) expect({ name: spec.name, writes: store.pendingWrites() }).toEqual({ name: spec.name, writes: step.pendingWrites });
        if (step.savedWrites) expect({ name: spec.name, writes: store.takeSavedWrites() }).toEqual({ name: spec.name, writes: step.savedWrites });
        if (step.saveNamedQuery) store.saveNamedQuery(step.saveNamedQuery);
        if (step.namedQuery) expect({ name: spec.name, record: store.namedQuery(step.namedQuery) ?? null }).toEqual({ name: spec.name, record: step.record });
        if (step.saveBundle) store.saveBundle(step.saveBundle);
        if (step.bundle) expect({ name: spec.name, record: store.bundle(step.bundle) ?? null }).toEqual({ name: spec.name, record: step.record });
        if (step.restore) {
          const saved = JSON.parse(store.trimmed(Number.MAX_SAFE_INTEGER));
          store = new LocalCache(DATABASE);
          store.restore(saved);
        }
        if (step.clear) store.clear();
      }
    }
  });

  test("a trimmed save drops the oldest documents first", () => {
    const store = new LocalCache(DATABASE);
    for (const id of ["a", "b", "c"]) store.remember(`cities/${id}`, { path: `cities/${id}`, fields: {}, createTime: null, updateTime: null });
    const whole = store.trimmed(Number.MAX_SAFE_INTEGER);
    const trimmed = JSON.parse(store.trimmed(whole.length - 1));
    expect(trimmed.documents.map((saved: Wire) => saved.path)).toEqual(["cities/b", "cities/c"]);
  });
});

describe("Firestore bundles", () => {
  test("load documents and named queries as the shared vectors say", () => {
    for (const spec of bundles.cases as Wire[]) {
      const store = new LocalCache(DATABASE);
      for (const load of spec.loads as Wire[]) {
        const reported: LoadBundleTaskProgress[] = [];
        let code = "none";
        try {
          applyBundle(store, new TextEncoder().encode(load.bundle), (progress) => reported.push(progress));
        } catch (error) {
          code = (error as { code: string }).code;
        }
        expect({ name: spec.name, code }).toEqual({ name: spec.name, code: load.code ?? "none" });
        if (!load.code) expect({ name: spec.name, reported }).toEqual({ name: spec.name, reported: load.progress });
      }
      for (const lookup of spec.lookups as Wire[]) {
        expect({ name: spec.name, ...lookupOf(store, lookup.path, lookup) }).toEqual({ name: spec.name, ...wantedLookup(lookup.path, lookup) });
      }
      for (const named of (spec.namedQueries ?? []) as Wire[]) {
        const record = store.namedQuery(named.name);
        if (named.missing) {
          expect({ name: named.name, record: record ?? null }).toEqual({ name: named.name, record: null });
          continue;
        }
        const parent = record?.parent.split("/").slice(5);
        expect({ name: named.name, parent }).toEqual({ name: named.name, parent: named.parent });
      }
    }
  });

  test("a loaded bundle answers cache reads and named queries", async () => {
    const firestore = memoryFirestore();
    const [first] = bundles.cases as Wire[];
    const seen: string[] = [];
    const task = loadBundle(firestore, first!.loads[0].bundle);
    task.onProgress((progress) => seen.push(progress.taskState));
    const progress = await task;
    expect(progress.taskState).toBe("Success");
    expect([seen[0], seen[seen.length - 1]]).toEqual(["Running", "Success"]);
    const la = await getDocFromCache(doc(firestore, "cities/LA"));
    expect([la.exists(), la.metadata.fromCache, la.metadata.hasPendingWrites, la.get("pop")]).toEqual([true, true, false, 400]);
    expect((await getDocFromCache(doc(firestore, "cities/GONE"))).exists()).toBe(false);
    expect(await codeOf(() => getDocFromCache(doc(firestore, "cities/NOPE")))).toBe("firestore/unavailable");
    const cities = await getDocsFromCache(collection(firestore, "cities"));
    expect([cities.docs.map((found) => found.id), cities.metadata.fromCache]).toEqual([["LA", "ZU"], true]);
    for (const named of first!.namedQueries as Wire[]) {
      const found = await namedQuery(firestore, named.name);
      if (named.missing) {
        expect(found).toBe(null);
        continue;
      }
      expect({ name: named.name, structured: found!.structured(), parent: found!.state.parent }).toEqual({
        name: named.name,
        structured: named.structured,
        parent: named.parent,
      });
    }
    expect(await codeOf(() => loadBundle(firestore, '12{"metadata":'))).toBe("core/invalid-argument");
  });
});

describe("Firestore offline reads", () => {
  test("come from the cache and show waiting writes", async () => {
    const firestore = memoryFirestore();
    await disableNetwork(firestore);
    const reference = doc(firestore, "cities/SF");
    expect(await codeOf(() => getDoc(reference))).toBe("firestore/unavailable");
    void setDoc(reference, { pop: 9 });
    const snapshot = await getDoc(reference);
    expect([snapshot.exists(), snapshot.metadata.hasPendingWrites, snapshot.get("pop")]).toEqual([true, true, 9]);
    const found = await getDocs(query(collection(firestore, "cities"), where("pop", ">", 1), orderBy("pop", "desc")));
    expect([found.size, found.metadata.fromCache, found.metadata.hasPendingWrites]).toEqual([1, true, true]);
  });

  test("clearPersistence needs an unused or terminated instance", async () => {
    const firestore = memoryFirestore();
    await clearPersistence(firestore);
    expect(await codeOf(() => getDocFromCache(doc(firestore, "a/b")))).toBe("firestore/unavailable");
    expect(await codeOf(() => clearPersistence(firestore))).toBe("firestore/failed-precondition");
    await terminate(firestore);
    await clearPersistence(firestore);
  });
});

describe("Firestore index configuration", () => {
  test("is checked as the shared vectors say and otherwise ignored", async () => {
    for (const spec of indexes.cases as Wire[]) {
      let found: unknown;
      try {
        found = { count: parseIndexConfiguration(spec.config) };
      } catch (error) {
        found = { code: (error as { code: string }).code };
      }
      expect({ name: spec.name, found }).toEqual({ name: spec.name, found: spec.code ? { code: spec.code } : { count: spec.count } });
    }
    expect(getPersistentCacheIndexManager(memoryFirestore())).toBe(null);
    const persistent = new Firestore(app);
    await setIndexConfiguration(persistent, { indexes: [] });
    const manager = getPersistentCacheIndexManager(persistent)!;
    await enablePersistentCacheIndexAutoCreation(manager);
    expect(manager.autoCreation).toBe(true);
    await disablePersistentCacheIndexAutoCreation(manager);
    await deleteAllPersistentCacheIndexes(manager);
    expect(manager.autoCreation).toBe(false);
  });
});

const {
  add,
  and,
  array,
  ascending,
  average,
  conditional,
  constant,
  countAll,
  equal,
  equalAny,
  exists,
  field,
  greaterThan,
  lessThan,
  map,
  not,
  or,
  stringConcat,
  timestampAdd,
  toLower,
  variable,
} = pipelines;

function builders(fs: Firestore): Record<string, () => Wire> {
  const source = () => fs.pipeline();
  const cities = () => source().collection("cities");
  const request = (pipeline: Pipeline) => pipeline.toRequest();
  return {
    "collection-where-select": () => request(cities().where(field("pop").greaterThan(100)).select("name", field("pop").as("people"))),
    "collection-group-sort-offset-limit": () =>
      request(source().collectionGroup("landmarks").sort(field("pop").descending(), ascending("name")).offset(2).limit(5)),
    "database-aggregate": () =>
      request(source().database().aggregate({ accumulators: [countAll().as("total"), average("pop").as("mean")], groups: ["state"] })),
    "documents-add-remove": () =>
      request(source().documents(["cities/LA", doc(fs, "cities/SF")]).addFields(add("pop", 1).as("next")).removeFields("secret")),
    distinct: () => request(cities().distinct("state", toLower("name").as("lower"))),
    "find-nearest": () =>
      request(
        cities().findNearest({
          field: "embedding",
          vectorValue: vector([1.5, 2.5]),
          distanceMeasure: "cosine",
          limit: 3,
          distanceField: "distance",
        }),
      ),
    search: () => request(cities().search({ query: "pizza" })),
    define: () => request(cities().define(field("pop").multiply(2).as("double")).where(variable("double").greaterThan(10))),
    "replace-with": () => request(cities().replaceWith("meta")),
    "sample-documents": () => request(cities().sample(10)),
    "sample-percentage": () => request(cities().sample({ percentage: 0.25 })),
    union: () => request(cities().union(source().collection("towns"))),
    unnest: () => request(cities().unnest(field("tags").as("tag"), "index")),
    "raw-stage": () => request(cities().rawStage("custom", [field("a"), 1], { flag: true })),
    "boolean-logic": () =>
      request(cities().where(and(equal("state", "CA"), or(lessThan("pop", 10), not(exists("pop"))), equalAny("kind", ["a", "b"])))),
    "function-arguments": () =>
      request(
        cities().select(
          conditional(greaterThan("pop", 100), "big", "small").as("size"),
          stringConcat("name", "!").as("loud"),
          timestampAdd("at", "day", 1).as("next"),
          map({ a: field("x"), b: 1 }).as("m"),
          array([field("x"), 2]).as("arr"),
        ),
      ),
    "reference-constant": () => request(cities().where(equal("ref", doc(fs, "cities/LA")))),
    "create-from-query": () =>
      request(source().createFrom(query(collection(fs, "cities"), where("state", "==", "CA"), orderBy("pop", "desc"), limit(2)))),
    "create-from-limit-to-last": () =>
      request(source().createFrom(query(collection(fs, "cities/LA/landmarks"), orderBy("pop"), limitToLast(3)))),
    "create-from-collection-group": () => request(source().createFrom(collectionGroup(fs, "landmarks"))),
    "execute-options": () => cities().toRequest({ indexMode: "recommended" }),
    "duplicate-alias": () => request(cities().select(field("a").as("x"), field("b").as("x"))),
    "empty-sort": () => request(cities().sort()),
    "percentage-above-one": () => request(cities().sample({ percentage: 1.5 })),
    "query-with-cursor": () => request(source().createFrom(query(collection(fs, "cities"), orderBy("pop"), startAt(1)))),
    "collection-group-with-slash": () => request(source().collectionGroup("a/b")),
    "document-path-of-a-collection": () => request(source().documents(["cities"])),
  };
}

describe("Firestore pipelines", () => {
  test("every expression function carries its wire name", () => {
    const table = pipelines as unknown as Record<string, (...args: unknown[]) => { toWire(fs: Firestore): Wire }>;
    const fs = memoryFirestore();
    for (const [api, wire] of pipelineVectors.functions as [string, string][]) {
      const built = table[api]!("x").toWire(fs);
      expect({ api, name: built.functionValue.name }).toEqual({ api, name: wire });
    }
  });

  test("encode the executePipeline request as the shared vectors say", () => {
    const build = builders(memoryFirestore());
    for (const spec of pipelineVectors.requests as Wire[]) {
      expect({ name: spec.name, request: build[spec.name]!() }).toEqual({ name: spec.name, request: spec.request });
    }
    for (const spec of pipelineVectors.invalid as Wire[]) {
      let code = "none";
      try {
        build[spec.name]!();
      } catch (error) {
        code = (error as { code: string }).code;
      }
      expect({ name: spec.name, code }).toEqual({ name: spec.name, code: spec.code });
    }
  });

  test("decode executePipeline responses into results", () => {
    const fs = memoryFirestore();
    const pipeline = fs.pipeline().collection("cities");
    for (const spec of pipelineVectors.responses as Wire[]) {
      let shown: Wire;
      try {
        const snapshot = PipelineSnapshot.fromResponse(pipeline, spec.response);
        shown = {
          results: snapshot.results.map((result) => ({
            path: result.ref?.path ?? null,
            id: result.id ?? null,
            data: result.data(),
            createTime: result.createTime?.toWire() ?? null,
            updateTime: result.updateTime?.toWire() ?? null,
          })),
          executionTime: snapshot.executionTime?.toWire() ?? null,
        };
      } catch (error) {
        shown = { code: (error as { code: string }).code };
      }
      const wanted = spec.code ? { code: spec.code } : { results: spec.results, executionTime: spec.executionTime };
      expect({ name: spec.name, shown }).toEqual({ name: spec.name, shown: wanted });
    }
  });

  test("a union only joins pipelines of one Firestore", async () => {
    const one = memoryFirestore();
    const two = memoryFirestore();
    const joined = () => one.pipeline().collection("cities").union(two.pipeline().collection("cities")).toRequest();
    expect(await codeOf(joined)).toBe("core/invalid-argument");
  });
});
