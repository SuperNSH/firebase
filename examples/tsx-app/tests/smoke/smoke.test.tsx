import { expect, open, test } from "nsh/test";
import { answers, LIVE_BODY, LIVE_PATH } from "./answers";
import { misses, tsx } from "./expected";

test("every product answers or fails as unavailable", async () => {
  const network = Object.fromEntries(
    Object.entries(answers).flatMap(([port, body]) =>
      ["GET", "POST"].map((method) => [
        `${method} http://127.0.0.1:${port}/*`,
        ({ url }: { url: string }) => ({ body: url.includes(LIVE_PATH) ? LIVE_BODY : JSON.stringify(body) }),
      ]),
    ),
  );
  const app = await open("./App.tsx", { network });
  await app.waitFor("id:smoke-done");
  const outcomes = new Map(
    app
      .texts()
      .filter((text) => text !== "done")
      .map((text): [string, string] => {
        const space = text.indexOf(" ");
        return [text.slice(0, space), text.slice(space + 1)];
      }),
  );
  expect(misses(tsx, outcomes)).toEqual([]);
});
