import { open, test } from "nsh/test";

const ENTRY = "../firestore-live-app.tsx";

const cases: [title: string, name: string, line: string][] = [
  ["two clients see each other's writes", "two-clients", "x:added,modified,removed y:added"],
  ["a write made offline shows at once and reaches the server on reconnect", "offline", "false true 1/s/n 1"],
  ["an unsubscribed listener hears nothing and leaves nothing behind", "unsubscribe", "1 1/true 0/0/0/0/false"],
];

for (const [title, name, line] of cases) {
  test(`${title}, against the emulator`, async () => {
    const app = await open(ENTRY, { network: "live" });
    await app.waitFor("text:ready");
    await app.press(`id:${name}`);
    await app.waitFor(`text:/^${name}: /`, { timeout: 30_000 });
    await app.waitFor(`text:${name}: ${line}`);
  });
}
