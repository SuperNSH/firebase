import { StreamProbe } from "stream-probe";

const ATTEMPTS = 3;

async function opened(work: () => Promise<string>): Promise<string> {
  let said = "";
  for (let attempt = 0; attempt < ATTEMPTS && !said.startsWith("opened"); attempt++) said = await work();
  return said;
}

export async function stream() {
  const [http, socket] = await Promise.all([
    opened(() => StreamProbe.http("https://www.gstatic.com/generate_204")),
    opened(() => StreamProbe.socket("wss://demo-nsh.firebaseio.com/.ws?v=5&ns=demo-nsh")),
  ]);
  return { http, socket };
}
