import { answers, LIVE_BODY, LIVE_PATH } from "../../examples/tsx-app/tests/smoke/answers";
import { misses, rust, tsx } from "../../examples/tsx-app/tests/smoke/expected";
import { targets } from "./targets";
import type { Launch } from "./targets";

const RESULT = /NSHFB-RESULT (\{.*\})/;
const CRASH =
  /panicked at|ERROR panic|uncaught exception|unhandled rejection|did not start|FATAL EXCEPTION|Fatal signal|RuntimeError: unreachable/i;
const RESULTS_WITHIN_MS = Number(process.env.SMOKE_RESULTS_WITHIN_MS ?? 180_000);
const ALIVE_FOR_MS = 20_000;

const [target, out, id, language] = process.argv.slice(2);
const start = targets[target ?? ""];
if (!start || !out || !id || (language !== "tsx" && language !== "rust" && !language?.startsWith("shows:"))) {
  console.error(`usage: launch.ts <${Object.keys(targets).join("|")}> <out dir> <app id> <tsx|rust|shows:TEXT>`);
  process.exit(2);
}

const stubs = Object.entries(answers).map(([port, body]) =>
  Bun.serve({
    hostname: "127.0.0.1",
    port: Number(port),
    fetch: ({ url }) => {
      const headers = {
        "Access-Control-Allow-Origin": "*",
        "Access-Control-Allow-Headers": "*",
        "Access-Control-Allow-Methods": "*",
      };
      if (new URL(url).pathname !== LIVE_PATH) return Response.json(body, { headers });
      return new Response(LIVE_BODY, { headers: { ...headers, "Content-Type": "text/event-stream" } });
    },
  }),
);

const lines: string[] = [];
const outcomes = new Map<string, string>();
let done = 0;
let crash = "";

function onLine(line: string): void {
  lines.push(line);
  if (CRASH.test(line) && !crash) crash = line;
  const result = RESULT.exec(line)?.[1];
  if (!result) return;
  const { name, outcome, done: count } = JSON.parse(result);
  if (typeof count === "number") done = count;
  else outcomes.set(name, outcome);
}

async function verdict(app: Launch): Promise<string[]> {
  const launchedAt = Date.now();
  const shows = language!.startsWith("shows:") ? language!.slice("shows:".length) : null;
  const finished = async () => (shows === null ? done > 0 && outcomes.size >= done : await app.shows(shows));
  while (true) {
    const gone = await app.gone();
    if (gone) return [`the app is gone: ${gone}`];
    if (crash) return [`the app crashed: ${crash}`];
    const ended = await finished();
    const elapsed = Date.now() - launchedAt;
    if (ended && elapsed >= ALIVE_FOR_MS) break;
    if (!ended && elapsed >= RESULTS_WITHIN_MS) {
      const missing = shows === null ? "finished NSHFB-RESULT" : JSON.stringify(shows);
      return [`no ${missing} within ${RESULTS_WITHIN_MS / 1000} s; got ${JSON.stringify([...outcomes])}`];
    }
    await Bun.sleep(1000);
  }
  return shows === null ? misses(language === "rust" ? rust : tsx, outcomes) : [];
}

let failures: string[];
try {
  const app = await start(out, id, onLine);
  failures = await verdict(app);
  await app.stop();
} catch (error) {
  failures = [`the launch failed: ${error}`];
}
for (const stub of stubs) stub.stop(true);
for (const [name, outcome] of [...outcomes].sort()) console.log(`${name}: ${outcome}`);
if (failures.length > 0) {
  console.log(`--- the last lines of the app's log\n${lines.slice(-200).join("\n")}\n---`);
  for (const failure of failures) console.log(`::error title=${target} launch::${failure}`);
  process.exit(1);
}
console.log(`${target}: the app stayed alive and every result is as expected`);
process.exit(0);
