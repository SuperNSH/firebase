import { existsSync, readFileSync, rmSync } from "node:fs";
import { mkdtemp } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, normalize } from "node:path";
import { $ } from "bun";
import { answers } from "../../examples/tsx-app/tests/smoke/answers";

export interface Launch {
  gone(): Promise<string | null>;
  shows(text: string): Promise<boolean>;
  stop(): Promise<void>;
}

type OnLine = (line: string) => void;
type Start = (out: string, id: string, onLine: OnLine) => Promise<Launch>;
type Child = Bun.Subprocess<"ignore", "pipe", "pipe">;

const NAME = "Smoke";

async function eachLine(stream: ReadableStream<Uint8Array>, onLine: OnLine): Promise<void> {
  const decoder = new TextDecoder();
  let rest = "";
  for await (const chunk of stream) {
    const parts = (rest + decoder.decode(chunk, { stream: true })).split(/\r?\n/);
    rest = parts.pop() ?? "";
    parts.forEach(onLine);
  }
  if (rest) onLine(rest);
}

function run(command: string[], onLine: OnLine): Child {
  const child = Bun.spawn(command, { stdin: "ignore", stdout: "pipe", stderr: "pipe" });
  void eachLine(child.stdout, onLine);
  void eachLine(child.stderr, onLine);
  return child;
}

function launchOf(child: Child, poll: () => void = () => {}): Launch {
  return {
    async gone() {
      poll();
      if (child.exitCode !== null) return `exit code ${child.exitCode}`;
      return child.signalCode === null ? null : `signal ${child.signalCode}`;
    },
    async shows() {
      throw new Error("only the web target reads the screen");
    },
    async stop() {
      child.kill();
      await child.exited;
    },
  };
}

const linux: Start = async (out, _id, onLine) => launchOf(run([join(out, NAME, NAME)], onLine));

const macos: Start = async (out, _id, onLine) =>
  launchOf(run([join(out, `${NAME}.app`, "Contents", "MacOS", NAME)], onLine));

const windows: Start = async (out, id, onLine) => {
  const log = join(process.env.APPDATA ?? "", id, "logs", "app.log");
  rmSync(log, { force: true });
  let read = 0;
  const poll = () => {
    if (!existsSync(log)) return;
    const lines = readFileSync(log, "utf8").split(/\r?\n/).slice(0, -1);
    lines.slice(read).forEach(onLine);
    read = lines.length;
  };
  return launchOf(run([join(out, NAME, `${NAME}.exe`)], onLine), poll);
};

const iosSimulator: Start = async (out, id, onLine) => {
  const { devices } = await $`xcrun simctl list devices available -j`.json();
  const runtimes = Object.entries(devices as Record<string, { udid: string; name: string }[]>)
    .filter(([runtime]) => runtime.includes("iOS"))
    .sort(([a], [b]) => b.localeCompare(a, undefined, { numeric: true }));
  const phone = runtimes.flatMap(([, list]) => list).find(({ name }) => name.startsWith("iPhone"));
  if (!phone) throw new Error("no iPhone simulator is installed");
  await $`xcrun simctl boot ${phone.udid}`.nothrow();
  await $`xcrun simctl bootstatus ${phone.udid} -b`;
  await $`xcrun simctl install ${phone.udid} ${join(out, `${NAME}.app`)}`;
  const predicate = `subsystem == "${id}"`;
  const log = run(
    ["xcrun", "simctl", "spawn", phone.udid, "log", "stream", "--level", "debug", "--style", "compact", "--predicate", predicate],
    onLine,
  );
  await Bun.sleep(5000);
  const launched = await $`xcrun simctl launch ${phone.udid} ${id}`.text();
  const pid = Number(launched.trim().split(" ").at(-1));
  if (!(pid > 0)) throw new Error(`simctl launch answered ${launched}`);
  return {
    async gone() {
      const found = await $`ps -p ${pid}`.nothrow().quiet();
      return found.exitCode === 0 ? null : `no process ${pid}`;
    },
    async shows() {
      throw new Error("only the web target reads the screen");
    },
    async stop() {
      log.kill();
      await $`xcrun simctl shutdown ${phone.udid}`.nothrow();
    },
  };
};

const android: Start = async (out, id, onLine) => {
  await $`adb install -r ${join(out, `${NAME}.apk`)}`;
  for (const port of Object.keys(answers)) await $`adb reverse tcp:${port} tcp:${port}`;
  await $`adb logcat -c`;
  let pid = "";
  const ofTheApp = (line: string) => pid !== "" && new RegExp(`\\(\\s*${pid}\\)`).test(line);
  const early: string[] = [];
  const log = run(["adb", "logcat", "-v", "brief"], (line) => {
    if (pid === "") early.push(line);
    else if (ofTheApp(line)) onLine(line);
  });
  await $`adb shell monkey -p ${id} -c android.intent.category.LAUNCHER 1`;
  const pidNow = async () => (await $`adb shell pidof ${id}`.nothrow().text()).trim();
  for (let tries = 0; pid === "" && tries < 30; tries++) {
    await Bun.sleep(500);
    pid = await pidNow();
  }
  if (pid === "") {
    early.slice(-200).forEach(onLine);
    throw new Error("the app has no process");
  }
  early.filter(ofTheApp).forEach(onLine);
  return {
    async gone() {
      const now = await pidNow();
      return now === pid ? null : `its process was ${pid} and is now ${now || "none"}`;
    },
    async shows() {
      throw new Error("only the web target reads the screen");
    },
    async stop() {
      log.kill();
      await $`adb shell am force-stop ${id}`;
    },
  };
};

const SHOWN_TEXT = `(() => {
  const read = (node) => node.nodeType === 3 ? node.data : [...(node.shadowRoot?.childNodes ?? []), ...node.childNodes].map(read).join(" ");
  return read(document.body);
})()`;

const web: Start = async (out, _id, onLine) => {
  const site = join(out, NAME);
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    async fetch(request) {
      const path = normalize(decodeURIComponent(new URL(request.url).pathname));
      const file = Bun.file(join(site, path === "/" ? "index.html" : path));
      return (await file.exists()) ? new Response(file) : new Response("not found", { status: 404 });
    },
  });
  const profile = await mkdtemp(join(tmpdir(), "smoke-chrome-"));
  let devtools = "";
  const chrome = run(
    ["google-chrome", "--headless=new", "--no-sandbox", "--no-first-run", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank"],
    (line) => {
      devtools ||= /DevTools listening on ws:\/\/([^/]+)/.exec(line)?.[1] ?? "";
    },
  );
  for (let tries = 0; devtools === "" && tries < 60; tries++) await Bun.sleep(500);
  if (devtools === "") throw new Error("Chrome did not start");
  const pages: { type: string; webSocketDebuggerUrl: string }[] = await (await fetch(`http://${devtools}/json/list`)).json();
  const page = pages.find(({ type }) => type === "page");
  if (!page) throw new Error("Chrome has no page");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = reject;
  });
  const waiting = new Map<number, (result: unknown) => void>();
  let sent = 0;
  let crashed = false;
  socket.onmessage = ({ data }) => {
    const { id, result, method, params } = JSON.parse(String(data));
    if (id !== undefined) waiting.get(id)?.(result);
    else if (method === "Runtime.consoleAPICalled") {
      onLine(params.args.map((arg: { value?: unknown; description?: string }) => String(arg.value ?? arg.description)).join(" "));
    } else if (method === "Runtime.exceptionThrown") {
      const { text, exception } = params.exceptionDetails;
      onLine(`uncaught exception: ${exception?.description ?? text}`);
    } else if (method === "Inspector.targetCrashed") crashed = true;
  };
  const send = (method: string, params: unknown = {}): Promise<unknown> =>
    new Promise((resolve, reject) => {
      const id = ++sent;
      const timer = setTimeout(() => reject(new Error(`Chrome did not answer ${method}`)), 10_000);
      waiting.set(id, (result) => {
        clearTimeout(timer);
        waiting.delete(id);
        resolve(result);
      });
      socket.send(JSON.stringify({ id, method, params }));
    });
  const evaluate = async (expression: string): Promise<unknown> => {
    const { result } = (await send("Runtime.evaluate", { expression, returnByValue: true })) as { result: { value: unknown } };
    return result.value;
  };
  for (const domain of ["Runtime", "Inspector", "Page"]) await send(`${domain}.enable`);
  await send("Page.navigate", { url: server.url.href });
  return {
    async gone() {
      if (crashed) return "the page crashed";
      if (chrome.exitCode !== null) return `Chrome exited with ${chrome.exitCode}`;
      const alive = await evaluate("1 + 1").catch(() => null);
      return alive === 2 ? null : "the page does not answer";
    },
    async shows(text) {
      return String(await evaluate(SHOWN_TEXT)).includes(text);
    },
    async stop() {
      socket.close();
      chrome.kill();
      server.stop(true);
    },
  };
};

export const targets: Record<string, Start> = { linux, macos, windows, "ios-simulator": iosSimulator, android, web };
