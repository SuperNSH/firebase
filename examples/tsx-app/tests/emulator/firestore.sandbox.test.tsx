import { open, test } from "nsh/test";

const ENTRY = "../firestore-sandbox-app.tsx";

const cases: [title: string, name: string, line: string][] = [
  ["documents by path", "path", "1 one false"],
  ["a document of every value type", "types", "yyyyyyyyyyyyyyyy"],
  ["updates, field values and merges", "update", "6 b,c false 1 2 3 false"],
  ["an update of a missing document fails", "update-missing", "firestore/not-found"],
  ["an added document can be deleted", "add", "true false"],
  ["composite queries", "composite", "LA | SF,NY | NY,DC | SF,LA | LA | LA,NY | NY,SF"],
  ["cursors and limits", "cursors", "DC,SF | LA,NY | SF,LA | LA,NY | NY"],
  ["a collection group query", "group", "LA/sandbox-landmarks/HW SF/sandbox-landmarks/GG"],
  ["aggregates", "aggregate", "4 1360 340 2"],
  ["a batch is written whole or not at all", "batch", "firestore/not-found false 2"],
  ["a transaction that lost to another write runs again", "contended", "11 2 11"],
  ["transactions of one document all count", "race", "3"],
  ["the rules deny a stranger", "denied", "firestore/permission-denied"],
  ["a mock user reaches what is its own", "mock-user", "true firestore/permission-denied"],
];

for (const [title, name, line] of cases) {
  test(`${title}, against the emulator`, async () => {
    const app = await open(ENTRY, { network: "live" });
    await app.waitFor("text:ready");
    await app.press(`id:${name}`);
    await app.waitFor(`text:/^${name}: /`, { timeout: 20_000 });
    await app.waitFor(`text:${name}: ${line}`);
  });
}
