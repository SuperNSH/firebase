import { demoOptions, FirebaseApp } from "nsh-firebase/core";
import {
  decodeValue,
  DocumentSnapshot,
  encodeValue,
  errorForResponse,
  FieldPath,
  FieldValue,
  Firestore,
  Transaction,
  WriteBatch,
  type Query,
  type SetOptions,
  type QueryFilterConstraint,
  type WhereFilterOp,
  and,
  or,
  where,
} from "nsh-firebase/firestore";
import { describe, expect, test } from "nsh/test";
import errors from "../../../contract/engine-vectors/firestore/errors.json";
import fieldPaths from "../../../contract/engine-vectors/firestore/field-paths.json";
import queries from "../../../contract/engine-vectors/firestore/queries.json";
import transactions from "../../../contract/engine-vectors/firestore/transactions.json";
import values from "../../../contract/engine-vectors/firestore/values.json";
import writes from "../../../contract/engine-vectors/firestore/writes.json";

type Wire = Record<string, any>;
type Spec = string | string[];
type Step = any[];

interface Case {
  name: string;
  code?: string;
  [key: string]: any;
}

const firestore = new Firestore(new FirebaseApp("firestore-vectors", demoOptions()));

async function outcome(work: () => unknown): Promise<unknown> {
  try {
    return { value: await work() };
  } catch (error) {
    return { code: (error as { code?: string }).code ?? String(error) };
  }
}

async function check(cases: Case[], wanted: string, run: (spec: Case) => unknown): Promise<void> {
  expect(cases.length > 0).toBe(true);
  for (const spec of cases) {
    const expected = spec.code ? { code: spec.code } : { value: spec[wanted] };
    expect({ name: spec.name, ...((await outcome(() => run(spec))) as object) }).toEqual({
      name: spec.name,
      ...expected,
    });
  }
}

const field = (spec: Spec) => (Array.isArray(spec) ? new FieldPath(...spec) : spec);

function filter([kind, ...rest]: Step): QueryFilterConstraint {
  if (kind === "and") return and(...(rest[0] as Step[]).map(filter));
  if (kind === "or") return or(...(rest[0] as Step[]).map(filter));
  return where(field(rest[0]), rest[1] as WhereFilterOp, decodeValue(rest[2], firestore));
}

type Cursor = "startAt" | "startAfter" | "endAt" | "endBefore";

function apply(query: Query, step: Step): Query {
  const [kind, operand, direction] = step;
  switch (kind) {
    case "orderBy":
      return query.orderBy(field(operand), direction);
    case "limit":
      return query.limit(operand);
    case "limitToLast":
      return query.limitToLast(operand);
    case "where":
    case "and":
    case "or":
      return query.where(filter(step));
  }
  if (!kind.endsWith("Document")) {
    return query[kind as Cursor](...operand.map((value: Wire) => decodeValue(value, firestore)));
  }
  const reference = firestore.doc(operand.path);
  const stored = { segments: [...reference.segments], fields: operand.fields, createTime: null, updateTime: null };
  return query[kind.replace("Document", "") as Cursor](new DocumentSnapshot(reference, stored));
}

function data(wire: Wire): any {
  switch (wire.sentinel) {
    case "deleteField":
      return FieldValue.delete();
    case "serverTimestamp":
      return FieldValue.serverTimestamp();
    case "arrayUnion":
      return FieldValue.arrayUnion(...wire.elements.map(data));
    case "arrayRemove":
      return FieldValue.arrayRemove(...wire.elements.map(data));
    case "increment":
      return FieldValue.increment(data(wire.operand));
    case "minimum":
      return FieldValue.minimum(data(wire.operand));
    case "maximum":
      return FieldValue.maximum(data(wire.operand));
  }
  if (wire.mapValue) return fields(wire.mapValue.fields);
  if (wire.arrayValue?.values) return wire.arrayValue.values.map(data);
  return decodeValue(wire, firestore);
}

function fields(wire: Wire): Wire {
  return Object.fromEntries(Object.entries(wire).map(([key, value]) => [key, data(value)]));
}

function setOptions(options?: { merge?: boolean; mergeFields?: Spec[] }): SetOptions | undefined {
  return options?.mergeFields ? { mergeFields: options.mergeFields.map(field) } : options;
}

async function written(spec: Case): Promise<unknown> {
  const sent: unknown[] = [];
  const batch = new WriteBatch(
    Object.assign(Object.create(firestore) as Firestore, {
      commit: async (batched: unknown[]) => void sent.push(...batched),
    }),
  );
  const reference = batch.firestore.doc(spec.path);
  if (spec.op === "delete") batch.delete(reference);
  else if (spec.op === "set") {
    const options = setOptions(spec.options);
    if (options) batch.set(reference, fields(spec.data), options);
    else batch.set(reference, fields(spec.data));
  } else if (spec.pairs) {
    const [first, value, ...rest] = spec.pairs.flatMap(([path, wire]: [Spec, Wire]) => [field(path), data(wire)]);
    batch.update(reference, first, value, ...rest);
  } else batch.update(reference, fields(spec.data));
  await batch.commit();
  return sent;
}

async function transacted(spec: Case): Promise<unknown> {
  let version: string | null = null;
  const local = Object.assign(Object.create(firestore) as Firestore, {
    lookup: async () => [version && { segments: [], fields: {}, createTime: null, updateTime: version }],
  });
  const transaction = new Transaction(local);
  for (const [path, updateTime] of spec.reads) {
    version = updateTime;
    await transaction.get(local.doc(path));
  }
  for (const [op, path, wire] of spec.ops) {
    const reference = local.doc(path);
    if (op === "set") transaction.set(reference, fields(wire));
    else if (op === "update") transaction.update(reference, fields(wire));
    else transaction.delete(reference);
  }
  return transaction.commitWrites();
}

const plain = (value: unknown): unknown => JSON.parse(JSON.stringify(value));

describe("the shared Firestore vectors", () => {
  test("values cross the wire unchanged", async () => {
    for (const { name, wire, encoded } of values.roundTrip as Case[]) {
      expect({ name, wire: encodeValue(decodeValue(wire, firestore)) }).toEqual({ name, wire: encoded ?? wire });
    }
  });

  test("values the client does not know are invalid data", () =>
    check(
      (values.invalid as Case[]).map((spec) => ({ ...spec, code: "firestore/invalid-data" })),
      "wire",
      ({ wire }) => decodeValue(wire, firestore),
    ));

  test("field paths are quoted and split", async () => {
    for (const { segments, text } of fieldPaths.quoting) {
      expect(new FieldPath(...segments).toString()).toBe(text);
    }
    const cases = fieldPaths.dotted.map((spec): Case => ({
      name: spec.text,
      ...(spec.segments ? { segments: spec.segments } : { code: "core/invalid-argument" }),
    }));
    await check(cases, "segments", ({ name }) => FieldPath.fromString(name).segments);
  });

  test("queries become structured queries", () =>
    check(queries as Case[], "query", ({ group, collection, steps }) => {
      const source: Query = group ? firestore.collectionGroup(group) : firestore.collection(collection);
      return plain((steps as Step[]).reduce(apply, source).structured());
    }));

  test("writes become commits", () => check(writes as Case[], "writes", async (spec) => plain(await written(spec))));

  test("transactions commit with what they read", () =>
    check(transactions as Case[], "writes", async (spec) => plain(await transacted(spec))));

  test("failures keep the server's code", () => {
    for (const { name, status, body, code, message } of errors as Case[]) {
      const error = errorForResponse(status, body);
      expect({ name, code: error.code, message: error.message }).toEqual({ name, code, message: `${code}: ${message}` });
    }
  });
});
