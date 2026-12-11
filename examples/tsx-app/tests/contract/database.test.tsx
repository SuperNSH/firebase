import { describe, expect, test } from "nsh/test";
import get from "../../../../contract/engine-vectors/database/get.json";
import listen from "../../../../contract/engine-vectors/database/listen.json";
import nodes from "../../../../contract/engine-vectors/database/nodes.json";
import presence from "../../../../contract/engine-vectors/database/presence.json";
import transactions from "../../../../contract/engine-vectors/database/transactions.json";
import writes from "../../../../contract/engine-vectors/database/writes.json";
import { type EngineListener, SyncEngine } from "../../../../tsx/database/engine";
import { compareNames, type Node, nodeFromJson, parsePath } from "../../../../tsx/database/node";
import { type Json, type QueryParams, select, sortedEntries, wireQuery } from "../../../../tsx/database/query";

interface Operation {
  id: string;
  path: string;
  type: EngineListener["type"];
  query?: QueryParams;
  value: Json;
  priority?: Json;
  action: "o" | "om" | "oc";
  add?: number;
  quiet?: boolean;
}

interface Step {
  at?: number;
  auth?: string | null;
  lost?: boolean;
  cancelWrites?: boolean;
  receive?: unknown;
  receiveText?: string;
  listen?: Operation;
  unlisten?: string;
  set?: Operation;
  update?: Operation;
  onDisconnect?: Operation;
  transaction?: Operation;
  get?: Operation;
  sent?: unknown[];
  events?: string[];
  outputs?: string[];
}

interface Case {
  name: string;
  steps: Step[];
}

class Harness {
  private now = 0;
  private readonly engine = new SyncEngine(() => this.now);
  private readonly listeners = new Map<string, { operation: Operation; listener: EngineListener }>();
  private sent: unknown[] = [];
  private events: string[] = [];
  private outputs: string[] = [];

  run(steps: Step[]): void {
    for (const step of steps) {
      this.act(step);
      this.drain();
      if (step.sent) expect(this.takeSent()).toEqual(step.sent);
      if (step.events) expect(this.takeEvents()).toEqual(step.events);
      if (step.outputs) expect(this.takeOutputs()).toEqual(step.outputs);
    }
    expect(this.events).toEqual([]);
  }

  private takeSent(): unknown[] {
    const sent = this.sent;
    this.sent = [];
    return sent;
  }

  private takeEvents(): string[] {
    const events = this.events;
    this.events = [];
    return events;
  }

  private takeOutputs(): string[] {
    const outputs = this.outputs;
    this.outputs = [];
    return outputs;
  }

  private act(step: Step): void {
    const { engine } = this;
    if (step.at !== undefined) this.now = step.at;
    if (step.auth !== undefined) engine.changeAuth(step.auth);
    if (step.lost) engine.lost();
    if (step.cancelWrites) engine.cancelWrites();
    if (step.receive) engine.receive(JSON.stringify(step.receive));
    if (step.receiveText) engine.receive(step.receiveText);
    if (step.listen) this.listen(step.listen);
    if (step.unlisten) this.unlisten(step.unlisten);
    const { set, update, onDisconnect, transaction } = step;
    if (set) engine.set(parsePath(set.path), set.value, this.done(set.id), set.priority);
    if (update) engine.update(parsePath(update.path), update.value as { [key: string]: Json }, this.done(update.id));
    if (onDisconnect) {
      const { action, path, value, id, priority } = onDisconnect;
      engine.onDisconnect(action, parsePath(path), value, this.done(id), priority);
    }
    if (transaction) this.transact(transaction);
    if (step.get) {
      const { id, path, query = {} } = step.get;
      engine.get(parsePath(path), query, (error, node) => {
        this.events.push(error ? `${id} ${error.code}` : `${id} ok ${json(node)}`);
      });
    }
  }

  private listen(operation: Operation): void {
    const { id, path, type, query = {} } = operation;
    const listener: EngineListener = {
      type,
      event: ({ key, node, previous }) => this.events.push(`${id} ${type} ${key} ${json(node)} ${previous}`),
      cancel: (error) => this.events.push(`${id} ${error.code}`),
    };
    this.listeners.set(id, { operation, listener });
    this.engine.addListener(parsePath(path), query, listener);
  }

  private unlisten(id: string): void {
    const known = this.listeners.get(id);
    if (!known) throw new Error(`no listener ${id}`);
    this.engine.removeListener(parsePath(known.operation.path), known.operation.query ?? {}, known.listener);
  }

  private transact({ id, path, add, quiet }: Operation): void {
    this.engine.transaction(
      parsePath(path),
      (current) => (add === undefined ? undefined : (typeof current === "number" ? current : 0) + add),
      !quiet,
      (error, committed, node) => {
        const outcome = committed ? "committed" : "aborted";
        this.events.push(error ? `${id} ${error.code}` : `${id} ${outcome} ${json(node)}`);
      },
    );
  }

  private done(id: string): (error: { code: string } | null) => void {
    return (error) => this.events.push(`${id} ${error?.code ?? "ok"}`);
  }

  private drain(): void {
    for (let outputs = this.engine.take(); outputs.length > 0; outputs = this.engine.take()) {
      for (const output of outputs) {
        switch (output.kind) {
          case "send":
            this.sent.push((JSON.parse(output.message) as { d: unknown }).d);
            break;
          case "run":
            output.run();
            break;
          case "drop":
            this.outputs.push(`drop${output.refreshToken ? " refresh" : ""}${output.stop ? " stop" : ""}`);
            break;
          case "host":
            this.outputs.push(`host ${output.host}`);
            break;
          default:
            this.outputs.push(output.kind);
        }
      }
    }
  }
}

const json = (node: Node) => JSON.stringify(node.toJson(true));

for (const [group, cases] of Object.entries({ get, listen, presence, transactions, writes })) {
  describe(`the database engine: ${group}`, () => {
    for (const { name, steps } of cases as unknown as Case[]) {
      test(name, () => new Harness().run(steps));
    }
  });
}

describe("database values", () => {
  test("hash as the server hashes them", () => {
    for (const [value, hash] of nodes.hashes as [Json, string][]) expect(nodeFromJson(value).hash()).toBe(hash);
  });

  test("read back as the app wrote them", () => {
    for (const [value, read] of nodes.values as [Json, Json][]) expect(nodeFromJson(value).toJson()).toEqual(read);
  });

  test("are named and ordered by a query as the server does", () => {
    const children = nodeFromJson(nodes.queried as Json);
    for (const { query, wire, keys } of nodes.queries as { query: QueryParams; wire: unknown; keys: string[] }[]) {
      expect(wireQuery(query)).toEqual(wire as { [key: string]: Json });
      expect(sortedEntries(query, select(query, children)).map(([key]) => key)).toEqual(keys);
    }
  });

  test("have keys in number order, then in letter order", () => {
    expect([...nodes.order].reverse().sort(compareNames)).toEqual(nodes.order);
  });
});
