import { mount, signal, Text, View } from "nsh";
import { connectSocket, demoOptions, type FirebaseError, initializeApp, toFirebaseError } from "nsh-firebase/core";
import {
  connectDatabaseEmulator,
  Database,
  type DatabaseReference,
  type DatabaseSocket,
  equalTo,
  get,
  goOffline,
  goOnline,
  increment,
  limitToLast,
  onChildAdded,
  onChildChanged,
  onChildMoved,
  onChildRemoved,
  onDisconnect,
  onValue,
  orderByChild,
  orderByPriority,
  query,
  type QueryConstraint,
  ref,
  remove,
  runTransaction,
  serverTimestamp,
  set,
  setWithPriority,
  update,
} from "nsh-firebase/database";

const HOST = "http://127.0.0.1:19000";
const app = initializeApp(demoOptions());

class Client {
  readonly db: Database;
  private socket: DatabaseSocket | null = null;

  constructor(url?: string) {
    this.db = new Database(app, {
      url,
      openSocket: async (address) => {
        this.socket = await connectSocket(address);
        return this.socket;
      },
    });
  }

  at(place: string): DatabaseReference {
    return ref(this.db, `sandbox-live/${place}`);
  }

  async drop(): Promise<void> {
    await this.socket?.close();
  }
}

async function until(met: () => boolean, what: () => string): Promise<void> {
  for (let tries = 0; tries < 500; tries++) {
    if (met()) return;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error(`never happened: ${what()}`);
}

async function heard(seen: string[], expected: string): Promise<void> {
  await until(() => seen.includes(expected), () => `${expected} in ${seen.join(" ")}`);
}

function values(place: DatabaseReference): { seen: string[]; codes: string[] } {
  const seen: string[] = [];
  const codes: string[] = [];
  onValue(
    place,
    (snapshot) => seen.push(JSON.stringify(snapshot.val())),
    (error) => codes.push(error.code),
  );
  return { seen, codes };
}

async function fresh(client: Client, name: string): Promise<string> {
  await remove(client.at(name));
  return name;
}

function mockToken(user: string, iat: number): string {
  const encode = (part: object) => btoa(JSON.stringify(part)).replace(/=+$/, "");
  const iss = "https://securetoken.google.com/demo-nsh";
  const times = { iat, auth_time: iat, exp: 4_000_000_000 };
  return `${encode({ alg: "none", type: "JWT" })}.${encode({ iss, aud: "demo-nsh", sub: user, user_id: user, ...times })}.`;
}

async function children(): Promise<string> {
  const [a, b] = [new Client(), new Client()];
  const name = await fresh(a, "children");
  const seen: string[] = [];
  const list = query(b.at(name), orderByChild("n"));
  onChildAdded(list, (child, previous) => seen.push(`+${child.key}<${previous}`));
  onChildChanged(list, (child) => seen.push(`~${child.key}`));
  onChildMoved(list, (child, previous) => seen.push(`>${child.key}<${previous}`));
  onChildRemoved(list, (child) => seen.push(`-${child.key}`));
  await set(a.at(name), { x: { n: 1 }, y: { n: 2 } });
  await heard(seen, "+y<x");
  await update(a.at(name), { "x/n": 3 });
  await heard(seen, "~x");
  await remove(a.at(name).child("y"));
  await heard(seen, "-y");
  return seen.join(" ");
}

async function presence(): Promise<string> {
  const [a, b] = [new Client(), new Client()];
  const name = await fresh(a, "presence");
  const { seen } = values(b.at(name));
  await set(a.at(name), "here");
  await onDisconnect(a.at(name)).set("gone");
  await heard(seen, '"here"');
  await a.drop();
  await heard(seen, '"gone"');
  await set(a.at(name), "back");
  await heard(seen, '"back"');
  return "here gone back";
}

async function offline(): Promise<string> {
  const [a, b] = [new Client(), new Client()];
  const name = await fresh(a, "offline");
  const { seen } = values(b.at(name));
  await heard(seen, "null");
  goOffline(a.db);
  const written = set(a.at(name), "from offline");
  await new Promise((resolve) => setTimeout(resolve, 300));
  const before = seen.join(" ");
  goOnline(a.db);
  await written;
  await heard(seen, '"from offline"');
  return before;
}

async function ruledUrl(namespace: string, rules: object): Promise<string> {
  const ruled = await fetch(`${HOST}/.settings/rules.json?ns=${namespace}`, {
    method: "PUT",
    headers: { authorization: "Bearer owner" },
    body: JSON.stringify({ rules }),
  });
  if (!ruled.ok) throw new Error(`rules ${ruled.status}`);
  return `${HOST}?ns=${namespace}`;
}

async function refresh(): Promise<string> {
  const url = await ruledUrl("sandbox-rules", { ".read": "auth != null", ".write": "auth.uid === 'ada'" });
  const [a, b, stranger] = [new Client(url), new Client(url), new Client(url)];
  a.db.setAuthToken(mockToken("bob", 1));
  connectDatabaseEmulator(b.db, "127.0.0.1", 19_000, { mockUserToken: { sub: "ada" } });
  const denied = await get(stranger.at("token")).then(
    () => "read",
    (error: FirebaseError) => error.code,
  );
  const { seen, codes } = values(a.at("token"));
  await set(b.at("token"), "before");
  await heard(seen, '"before"');
  a.db.setAuthToken(mockToken("bob", 2));
  await set(b.at("token"), "after");
  await heard(seen, '"after"');
  const refused = await set(a.at("token"), "bob").catch((error: FirebaseError) => error.code);
  a.db.setAuthToken(null);
  await until(() => codes.length > 0, () => "the listener is revoked");
  return [denied, refused, ...codes].join(" ");
}

async function transactions(): Promise<string> {
  const [a, b] = [new Client(), new Client()];
  const name = await fresh(a, "transactions");
  const count = (client: Client) => runTransaction(client.at(name), (current: number | null) => (current ?? 0) + 1);
  const done = await Promise.all([a, b, a, b, a, b].map(count));
  const total = (await get(a.at(name))).val();
  return `${done.filter(({ committed }) => committed).length} ${total}`;
}

async function queries(): Promise<string> {
  const indexed = { "sandbox-live": { queries: { ".indexOn": ["n"] } } };
  const a = new Client(await ruledUrl("sandbox-queries", { ".read": true, ".write": true, ...indexed }));
  const name = await fresh(a, "queries");
  await setWithPriority(a.at(name).child("p"), { n: 1 }, 2);
  await setWithPriority(a.at(name).child("q"), { n: 2 }, 1);
  await set(a.at(name).child("r"), { n: 2, at: serverTimestamp(), total: increment(4) });
  const keys = async (...constraints: QueryConstraint[]) =>
    (await get(query(a.at(name), ...constraints))).children.map(({ key }) => key).join("");
  const total = (await get(a.at(name).child("r/total"))).val();
  const orders = [
    await keys(orderByPriority()),
    await keys(orderByChild("n"), equalTo(2)),
    await keys(orderByChild("n"), limitToLast(1)),
  ];
  return `${orders.join(" ")} ${total}`;
}

async function large(): Promise<string> {
  const [a, b] = [new Client(), new Client()];
  const name = await fresh(a, "large");
  const text = "\u00e9\u{1f600}".repeat(20_000);
  await set(a.at(name), text);
  return String((await get(b.at(name))).val() === text);
}

const SCENARIOS = { children, presence, offline, refresh, transactions, queries, large };

export function DatabaseLiveApp() {
  const line = signal("ready");
  const run = (name: string, scenario: () => Promise<string>) => {
    scenario().then(
      (answer) => line.set(`${name}: ${answer}`),
      (error: unknown) => line.set(`${name} failed: ${toFirebaseError(error).message}`),
    );
  };
  return (
    <View>
      <Text testID="line">{line()}</Text>
      {Object.entries(SCENARIOS).map(([name, scenario]) => (
        <View testID={name} role="button" onPress={() => run(name, scenario)}>
          <Text>{name}</Text>
        </View>
      ))}
    </View>
  );
}

mount(DatabaseLiveApp);
