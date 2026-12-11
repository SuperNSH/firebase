import { signal, Text, View } from "nsh";
import { demoOptions, initializeApp, toFirebaseError } from "nsh-firebase/core";
import { CrashlyticsBoundary, framesOf, getCrashlytics, type CustomKeyValue } from "nsh-firebase/crashlytics";

const STACK = [
  "    at run (app.js:3:9)",
  "    at app.js:4:1",
  "    at native",
  "load@https://a.test/app.js:7:2",
].join("\n");

function Breakable(props: { broken: boolean }) {
  const content = () => {
    if (props.broken) throw new Error("screen broke");
    return "whole";
  };
  return <Text>{content()}</Text>;
}

export function CrashlyticsExerciseApp() {
  const line = signal("ready");
  const broken = signal(false);

  initializeApp(demoOptions());
  const crashlytics = getCrashlytics();

  const call = (name: string, run: () => Promise<string>) => {
    run()
      .then((value) => line.set(`${name}: ${value}`))
      .catch((error) => line.set(`${name}: ${toFirebaseError(error).message}`));
  };

  const button = (id: string, label: string, onPress: () => void) => (
    <View testID={id} role="button" onPress={onPress} class="bg-primary p-2">
      <Text class="text-primary-foreground">{label}</Text>
    </View>
  );

  return (
    <View class="flex-1 gap-2 bg-background p-4">
      <Text testID="state">{line()}</Text>
      {button("log", "log", () => call("log", async () => {
        await crashlytics.log("payment screen shown");
        return "ok";
      }))}
      {button("user-id", "user id", () => call("user id", async () => {
        await crashlytics.setUserId("user-41");
        return "ok";
      }))}
      {button("key", "key", () => call("key", async () => {
        await crashlytics.setAttribute("difficulty", "hard");
        return "ok";
      }))}
      {button("keys", "keys", () => call("keys", async () => {
        await crashlytics.setAttributes({ level: 7, paid: true });
        return "ok";
      }))}
      {button("key-bad", "key bad", () =>
        call("key bad", async () => {
          await crashlytics.setAttribute("bad", null as unknown as CustomKeyValue);
          return "ok";
        }),
      )}
      {button("record-error", "record error", () => call("record error", async () => {
        await crashlytics.recordError({ code: 401, message: "payment declined" });
        return "ok";
      }))}
      {button("record-error-stack", "record error stack", () =>
        call("record error stack", async () => {
          await crashlytics.recordError({
            code: 500,
            message: "boom",
            stack: "at run (app.tsx:1)",
          });
          return "ok";
        }),
      )}
      {button("send", "send", () => call("send", async () => {
        await crashlytics.sendUnsentReports();
        return "ok";
      }))}
      {button("did-crash", "did crash", () => call("did crash", async () =>
        String(await crashlytics.didCrashOnPreviousExecution()),
      ))}
      {button("record-thrown", "record thrown", () => call("record thrown", async () => {
        const error = Object.assign(new TypeError("thrown here"), { code: "E_SAMPLE" });
        await crashlytics.recordError(error, { fatal: true, information: ["first", 2] });
        return "ok";
      }))}
      {button("frames", "frames", () => line.set(`frames: ${JSON.stringify(framesOf(STACK))}`))}
      {button("capture", "capture", () => call("capture", async () => {
        const messages: string[] = [];
        try {
          crashlytics.captureErrors(() => {
            throw new Error("sync boom");
          })();
        } catch (error) {
          messages.push((error as Error).message);
        }
        await crashlytics
          .captureErrors(() => Promise.reject(new Error("async boom")))()
          .catch((error: Error) => messages.push(error.message));
        messages.push(`fine ${crashlytics.captureErrors((a: number, b: number) => a + b)(1, 2)}`);
        return messages.join(", ");
      }))}
      {button("crash", "crash", () => call("crash", async () => {
        await crashlytics.crash();
        return "ok";
      }))}
      {button("break", "break", () => broken.set(true))}
      <CrashlyticsBoundary
        fallback={(error) => <Text>recovered from {error instanceof Error ? error.message : "?"}</Text>}
      >
        <Breakable broken={broken()} />
      </CrashlyticsBoundary>
    </View>
  );
}
