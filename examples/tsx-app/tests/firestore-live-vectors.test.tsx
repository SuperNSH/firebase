import {
  applyWrite,
  ChunkParser,
  compareValues,
  forwardBody,
  LiveEngine,
  type LiveDoc,
  type LiveTarget,
  type Outcome,
  type Raised,
} from "nsh-firebase/firestore";
import { describe, expect, test } from "nsh/test";
import channel from "../../../contract/engine-vectors/firestore/channel.json";
import matching from "../../../contract/engine-vectors/firestore/matching.json";
import mutations from "../../../contract/engine-vectors/firestore/mutations.json";
import order from "../../../contract/engine-vectors/firestore/order.json";
import watch from "../../../contract/engine-vectors/firestore/watch.json";

type Wire = Record<string, any>;

const DATABASE = "projects/demo-nsh/databases/(default)";
const name = (path: string) => `${DATABASE}/documents/${path}`;

function shape(raised: Raised, expected: Wire | undefined): Wire {
  const data = expected?.data
    ? { data: Object.fromEntries(Object.keys(expected.data).map((path) => [path, raised.docs.find((doc) => doc.path === path)?.fields])) }
    : {};
  return {
    id: raised.id,
    docs: raised.docs.map((doc) => doc.path),
    changes: raised.changes.map((change) => [change.type, change.doc.path, change.oldIndex, change.newIndex]),
    fromCache: raised.fromCache,
    hasPendingWrites: raised.hasPendingWrites,
    pending: raised.docs.filter((doc) => doc.pending).map((doc) => doc.path),
    ...data,
  };
}

function outcomeOf(outcome: Outcome, step: Wire): Wire {
  return {
    raised: outcome.raised.map((raised, index) => shape(raised, step.raised?.[index])),
    errors: outcome.errors.map(({ id, code }) => ({ id, code })),
    relisten: outcome.relisten,
  };
}

function run(engine: LiveEngine, step: Wire): Outcome {
  const none: Outcome = { raised: [], errors: [], relisten: [] };
  if (step.listen) return engine.listen(step.listen.id, step.listen.target, step.listen.includeMetadataChanges ?? false);
  if (step.unlisten !== undefined) return engine.unlisten(step.unlisten);
  if (step.watch) return engine.watch(step.watch);
  if (step.write) return engine.write(step.write.batch, step.write.writes);
  if (step.ack) return engine.acknowledge(step.ack.batch, step.ack.commitTime);
  if (step.reject !== undefined) return engine.reject(step.reject);
  if ("online" in step) return engine.setOnline(step.online);
  if (step.sizes) expect(engine.sizes()).toEqual(step.sizes);
  if (step.resumeToken) expect(engine.resumeToken(step.resumeToken.id)).toBe(step.resumeToken.token);
  return none;
}

describe("the shared Firestore live vectors", () => {
  test("values sort in the Firestore order", () => {
    const groups = order.ascending as Wire[][];
    expect(groups.length > 0).toBe(true);
    groups.forEach((left, i) =>
      groups.forEach((right, j) => {
        for (const a of left) {
          for (const b of right) {
            expect({ a, b, order: compareValues(a, b) }).toEqual({ a, b, order: Math.sign(i - j) });
          }
        }
      }),
    );
  });

  test("queries match and order documents the way the server does", () => {
    for (const spec of matching.cases as Wire[]) {
      const engine = new LiveEngine(DATABASE);
      engine.listen(1, spec.target as LiveTarget);
      for (const doc of matching.docs as Wire[]) {
        engine.watch({ documentChange: { document: { name: name(doc.path), fields: doc.fields }, targetIds: [1] } });
      }
      engine.watch({ targetChange: { targetChangeType: "CURRENT", targetIds: [1] } });
      const [raised] = engine.watch({ targetChange: { readTime: "2026-01-01T00:00:00Z" } }).raised;
      expect({ name: spec.name, paths: raised?.docs.map((doc) => doc.path) }).toEqual({ name: spec.name, paths: spec.paths });
    }
  });

  test("writes apply to the local view", () => {
    for (const spec of mutations as Wire[]) {
      let doc: LiveDoc | null = spec.doc ? { path: "cities/LA", fields: spec.doc, createTime: null, updateTime: null } : null;
      for (const write of spec.writes) doc = applyWrite(doc, write, "cities/LA");
      expect({ name: spec.name, fields: doc?.fields ?? null }).toEqual({ name: spec.name, fields: spec.fields });
    }
  });

  test("targets raise snapshots as the scenarios say", () => {
    for (const scenario of watch as Wire[]) {
      const engine = new LiveEngine(DATABASE);
      scenario.steps.forEach((step: Wire, index: number) => {
        const where = `${scenario.name} #${index}`;
        const expected = { raised: step.raised ?? [], errors: step.errors ?? [], relisten: step.relisten ?? [] };
        expect({ where, ...outcomeOf(run(engine, step), step) }).toEqual({ where, ...expected });
      });
    }
  });

  test("channel chunks split where their lengths say", () => {
    for (const spec of channel.chunks as Wire[]) {
      const parser = new ChunkParser();
      let result: Wire;
      try {
        result = { arrays: (spec.input as string[]).flatMap((text) => parser.feed(text)) };
      } catch (error) {
        result = { code: (error as { code?: string }).code };
      }
      const expected = spec.code ? { code: spec.code } : { arrays: spec.arrays };
      expect({ name: spec.name, ...result }).toEqual({ name: spec.name, ...expected });
    }
  });

  test("forward channel bodies carry each message as JSON", () => {
    for (const spec of channel.bodies as Wire[]) {
      expect({ name: spec.name, body: forwardBody(spec.messages, spec.offset) }).toEqual({ name: spec.name, body: spec.body });
    }
  });
});
