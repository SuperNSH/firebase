import { open, test } from "nsh/test";

async function plays(scenario: string, line: string): Promise<void> {
  const app = await open("../database-live-app.tsx", { network: "live" });
  await app.press(`id:${scenario}`);
  await app.waitFor(`text:${scenario}: ${line}`, { timeout: 20_000 });
}

test("a second client hears each child event", async () => {
  await plays("children", "+x<null +y<x >x<y ~x -y");
});

test("what was asked for a disconnect happens when the socket drops", async () => {
  await plays("presence", "here gone back");
});

test("a write made offline lands after the connection returns", async () => {
  await plays("offline", "null");
});

test("a listener outlives a refreshed token and ends with a revoked one", async () => {
  await plays("refresh", "database/permission-denied database/permission-denied database/permission-denied");
});

test("transactions of two clients add up", async () => {
  await plays("transactions", "6 6");
});

test("queries follow priorities, children and limits", async () => {
  await plays("queries", "rqp qr r 4");
});

test("a value longer than a frame arrives whole", async () => {
  await plays("large", "true");
});
