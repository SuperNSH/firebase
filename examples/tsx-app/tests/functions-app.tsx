import { mount, signal, Text, View } from "nsh";
import { demoOptions, initializeApp } from "nsh-firebase/core";
import { connectFunctionsEmulator, Functions, getFunctions, httpsCallable } from "nsh-firebase/functions";
import type { FunctionsError as WireError, HttpsCallableOptions, HttpsCallableStreamResult } from "nsh-firebase/functions";

function functionsFor(): Functions {
  const app = initializeApp(demoOptions(), "functions-ui");
  return new Functions(app);
}

function render(error: {
  code: string;
  message: string;
  nativeCode?: string | null;
  details?: unknown;
}): string {
    let message = error.message;
    if (message.startsWith(`${error.code}: `)) {
      message = message.slice(error.code.length + 2);
    } else if (message.startsWith(`${error.code} (`)) {
      const end = message.indexOf("): ");
      if (end !== -1) message = message.slice(end + 3);
    }
    const base = `${error.code}${error.nativeCode ? ` (${error.nativeCode})` : ""}: ${message}`;
  return error.details === undefined || error.details === null
    ? base
    : `${base} details=${JSON.stringify(error.details)}`;
}

export function FunctionsExerciseApp() {
  const line = signal("fn: ready");
  const sandbox = signal("fn: sandbox idle");

  const run = (name: string, data?: unknown) => {
    void (async () => {
      try {
        const result = await functionsFor().call(name, data);
        line.set(`fn: ${name} ok ${JSON.stringify(result)}`);
      } catch (error) {
        line.set(`fn: ${name} err ${render(error as WireError)}`);
      }
    })();
  };

  const show = (name: string, work: () => Promise<unknown>) => {
    void work().then(
      (result) => line.set(`fn: ${name} ok ${JSON.stringify(result)}`),
      (error) => line.set(`fn: ${name} err ${render(error as WireError)}`),
    );
  };

  const slow = (options: HttpsCallableOptions) => httpsCallable(functionsFor(), "slow", options)();

  const aborted = () => {
    const controller = new AbortController();
    setTimeout(() => controller.abort(), 1000);
    return slow({ signal: controller.signal });
  };

  const drain = async ({ data, stream }: HttpsCallableStreamResult) => {
    const chunks: unknown[] = [];
    for await (const chunk of stream) chunks.push(chunk);
    return { chunks, data: await data };
  };

  const streamThen = async (stop: "break" | "abort") => {
    const controller = new AbortController();
    const count = httpsCallable(functionsFor(), "count");
    const { data, stream } = await count.stream({ to: 3 }, { signal: controller.signal });
    const chunks: unknown[] = [];
    try {
      for await (const chunk of stream) {
        chunks.push(chunk);
        if (stop === "break") break;
        controller.abort();
      }
    } catch (error) {
      chunks.push((error as WireError).code);
    }
    const ending = await data.catch((error: WireError) => error.code);
    return { chunks, ending };
  };

  const urls = () => {
    const app = initializeApp({ ...demoOptions(), projectId: "my-proj" }, "functions-urls");
    const regional = getFunctions(app, "europe-west1");
    const domain = getFunctions(app, "https://api.example.com/v1/");
    const before = [getFunctions(app), regional, domain].map((functions) => functions.callableUrl("f"));
    connectFunctionsEmulator(domain, "127.0.0.1", 5001);
    const same = getFunctions(app, "europe-west1") === regional;
    return [...before, domain.callableUrl("f"), same];
  };

  const liveChecks = async () => {
    const functions = functionsFor();
    const code = (error: WireError) => `${error.code} ${JSON.stringify(error.details)}`;
    const failed = await functions.call("fail").then(String, code);
    const late = await functions.call("slow", null, { timeout: 1500 }).then(String, code);
    const counted = await drain(await httpsCallable(functions, "count").stream({ to: 3 }));
    const refused = await drain(await httpsCallable(functions, "count").stream({ to: -1 })).then(String, code);
    const whole = await drain(functions.stream("add", { a: 2, b: 3 }));
    return { failed, late, counted, refused, whole };
  };

  const runSandbox = () => {
    void (async () => {
      try {
        const functions = functionsFor();
        const ping = (await functions.call("ping", { from: "sandbox" })) as {
          pong?: unknown;
          sent?: { from?: unknown };
        };
        const add = (await functions.call("add", { a: 2, b: 3 })) as { sum?: unknown };
        const missing = await functions.call("missing").catch(
          (error: WireError) => `err=${error.code}`,
        );
        sandbox.set(
          `fn: sandbox ok ping(pong=${ping.pong === true},from=${String(ping.sent?.from)}) add(sum=${String(add.sum)}) missing(${String(missing)})`,
        );
      } catch (error) {
        sandbox.set(`fn: sandbox err ${render(error as WireError)}`);
      }
    })();
  };

  const button = (testID: string, label: string, onPress: () => void) => (
    <View testID={testID} role="button" onPress={onPress} class="bg-primary p-1 px-2">
      <Text class="text-primary-foreground">{label}</Text>
    </View>
  );

  return (
    <View class="flex-1 gap-1 bg-background p-2">
      <Text>{line()}</Text>
      <Text>{sandbox()}</Text>
      {button("fn-ping", "fn ping", () => run("ping"))}
      {button("fn-add", "fn add", () => run("add", { a: 1, b: 2 }))}
      {button("fn-bad-add", "fn bad add", () => run("add", { a: "x", b: 2 }))}
      {button("fn-weird", "fn weird", () => run("weird"))}
      {button("fn-missing", "fn missing", () => run("missing"))}
      {button("fn-details", "fn details", () => run("details"))}
      {button("fn-legacy", "fn legacy", () => run("legacy"))}
      {button("fn-slow", "fn slow", () => show("slow", () => slow({})))}
      {button("fn-timeout", "fn timeout", () => show("timeout", () => slow({ timeout: 2000 })))}
      {button("fn-abort", "fn abort", () => show("abort", aborted))}
      {button("fn-count", "fn count", () =>
        show("count", async () => drain(await httpsCallable(functionsFor(), "count").stream({ to: 3 }))))}
      {button("fn-silent", "fn silent", () =>
        show("silent", async () => drain(await httpsCallable(functionsFor(), "count", { timeout: 2000 }).stream())))}
      {button("fn-break", "fn break", () => show("break", () => streamThen("break")))}
      {button("fn-stream-abort", "fn stream abort", () => show("stream-abort", () => streamThen("abort")))}
      {button("fn-urls", "fn urls", () => show("urls", async () => urls()))}
      {button("fn-live", "fn live", () => show("live", liveChecks))}
      {button("fn-sandbox", "fn sandbox", runSandbox)}
    </View>
  );
}

mount(FunctionsExerciseApp);
