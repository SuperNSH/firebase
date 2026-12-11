import { type AI, getAI, getLiveGenerativeModel, type LiveModelParams, type LiveSession, type LiveSocket } from "nsh-firebase/ai";
import { deleteApp, demoOptions, type FirebaseApp, type FirebaseError, initializeApp } from "nsh-firebase/core";
import { type Backend, liveVectors } from "./vectors";

class ScriptedSocket implements LiveSocket {
  closeCode: number | null = null;
  closeReason: string | null = null;
  readonly written: object[] = [];
  private readonly incoming: (string | Uint8Array | null | Error)[] = [];
  private wake: () => void = () => {};

  send(message: string | Uint8Array | object | null | Error): void {
    const isRaw = message === null || typeof message === "string" || message instanceof Uint8Array || message instanceof Error;
    this.incoming.push(isRaw ? message : JSON.stringify(message));
    this.wake();
  }

  hangUp(code: number, reason: string): void {
    this.closeCode = code;
    this.closeReason = reason;
    this.send(null);
  }

  async read(): Promise<string | Uint8Array | null> {
    while (this.incoming.length === 0) {
      await new Promise<void>((resolve) => {
        this.wake = resolve;
      });
    }
    const message = this.incoming.shift()!;
    if (message instanceof Error) throw message;
    return message;
  }

  async write(message: string): Promise<void> {
    if (this.closeCode !== null) throw new Error("the socket is closed");
    this.written.push(JSON.parse(message));
  }

  async close(code = 1000, reason = ""): Promise<void> {
    if (this.closeCode === null) this.hangUp(code, reason);
  }
}

interface Opened {
  url: string;
  headers: Record<string, string> | undefined;
  socket: ScriptedSocket;
}

function scriptedServer(greeting: object | null = { setupComplete: {} }) {
  const opened: Opened[] = [];
  const connector = async (url: string, headers?: Record<string, string>) => {
    const socket = new ScriptedSocket();
    if (greeting) socket.send(greeting);
    opened.push({ url, headers, socket });
    return socket;
  };
  return { opened, connector, last: () => opened.at(-1)!.socket };
}

async function codeOf(work: () => unknown): Promise<string | null> {
  try {
    await work();
    return null;
  } catch (error) {
    return (error as FirebaseError).code ?? String(error);
  }
}

async function received(session: LiveSession): Promise<{ messages: object[]; code: string | null }> {
  const messages: object[] = [];
  const code = await codeOf(async () => {
    for await (const message of session.receive()) messages.push(message);
  });
  return { messages, code };
}

export function liveScenarios(
  app: FirebaseApp,
  aiOf: (backend: Backend) => AI,
): Record<string, () => Promise<unknown>> {
  const modelOf = (server: ReturnType<typeof scriptedServer>, params: LiveModelParams = { model: "gemini-x" }) =>
    getLiveGenerativeModel(aiOf("googleAI"), params, server.connector);

  const refusedBy = async (greeting: object | null, after: (socket: ScriptedSocket) => void = () => {}) => {
    const server = scriptedServer(greeting);
    const code = codeOf(() => modelOf(server).connect());
    while (server.opened.length === 0) await new Promise((resolve) => setTimeout(resolve, 5));
    after(server.last());
    return [await code, server.last().closeCode];
  };

  return {
    liveSetups: async () => {
      const results: object[] = [];
      for (const { backend, params, resumption } of liveVectors.setups) {
        const { opened, connector } = scriptedServer();
        const model = getLiveGenerativeModel(aiOf(backend), params as LiveModelParams, connector);
        const session = await model.connect(resumption);
        const [{ url, headers, socket }] = opened;
        results.push({ url, client: headers?.["X-Goog-Api-Client"] !== undefined, written: socket.written });
        await session.close();
      }
      return results;
    },

    liveMessages: async () => {
      const server = scriptedServer();
      const session = await modelOf(server).connect();
      for (const { server: message } of liveVectors.messages) server.last().send(message);
      server.last().send(new TextEncoder().encode(JSON.stringify(liveVectors.messages[0].server)));
      server.last().hangUp(1000, "");
      return { ...(await received(session)), isClosed: session.isClosed };
    },

    liveSends: async () => {
      const server = scriptedServer();
      const session = await modelOf(server).connect();
      await session.send("hi", false);
      await session.sendTextRealtime("t");
      await session.sendAudioRealtime({ mimeType: "audio/pcm", data: "AA==" });
      await session.sendVideoRealtime({ mimeType: "image/jpeg", data: "AA==" });
      await session.sendStartActivityRealtime();
      await session.sendStopActivityRealtime();
      await session.sendFunctionResponses([{ id: "1", name: "f", response: { ok: true } }]);
      return server.last().written.slice(1);
    },

    liveEnds: async () => {
      const server = scriptedServer();
      const model = modelOf(server);
      const codes: (string | null)[] = [];
      const ended = async (end: (socket: ScriptedSocket) => void) => {
        const session = await model.connect();
        end(server.last());
        const { code } = await received(session);
        codes.push(code);
        return session;
      };
      await ended((socket) => socket.hangUp(1011, "internal"));
      await ended((socket) => socket.send(new Error("reset")));
      await ended((socket) => socket.send("{oops"));
      await ended((socket) => socket.send({ error: { message: "late" } }));
      const session = await ended((socket) => socket.hangUp(1000, ""));
      codes.push(await codeOf(() => session.send("late")));
      codes.push((await received(session)).code);
      return codes;
    },

    liveCloses: async () => {
      const server = scriptedServer();
      const session = await modelOf(server).connect();
      const pending = received(session);
      await session.close();
      await session.close();
      const own = initializeApp(demoOptions(), "live");
      const other = await getLiveGenerativeModel(getAI(own), { model: "gemini-x" }, server.connector).connect();
      await deleteApp(own);
      return [await pending, server.opened[0].socket.closeCode, other.isClosed, server.last().closeCode];
    },

    liveResumes: async () => {
      const server = scriptedServer();
      const model = modelOf(server);
      const fixed = await model.connect();
      const refused = await codeOf(() => fixed.resumeSession());
      const session = await model.connect({});
      const pending = received(session);
      await session.resumeSession({ handle: "h" });
      server.last().send({ serverContent: { turnComplete: true } });
      server.last().hangUp(1000, "");
      return {
        refused,
        before: await pending,
        after: await received(session),
        setups: server.opened.map(({ socket }) => (socket.written[0] as { setup: { sessionResumption?: object } }).setup.sessionResumption ?? null),
      };
    },

    liveRefusals: async () => [
      await refusedBy({ serverContent: {} }),
      await refusedBy({ error: { message: "no" } }),
      await refusedBy(null, (socket) => socket.hangUp(1008, "policy")),
      await refusedBy(null),
    ],

    liveUnreachable: async () => codeOf(() => getLiveGenerativeModel(aiOf("googleAI"), { model: "gemini-x" }).connect()),
  };
}
