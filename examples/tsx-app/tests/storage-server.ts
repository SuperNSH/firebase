import type { StubRequest, StubResponse } from "nsh/test";

export const ORIGIN = "http://127.0.0.1:19199";
export const BUCKET = "demo-nsh.firebasestorage.app";
export const OBJECTS = `${ORIGIN}/v0/b/${BUCKET}/o`;

export interface SeenRequest {
  method: string;
  url: string;
  command: string;
  headers: Record<string, string>;
  body: string;
}

interface Session {
  name: string;
  body: string;
  final: boolean;
}

export class StorageServer {
  readonly seen: SeenRequest[] = [];
  readonly objects = new Map<string, { body: string; metadata: Record<string, unknown> }>();
  readonly sessions = new Map<string, Session>();
  readonly answers: ((request: SeenRequest) => StubResponse | null)[] = [];

  get routes(): Record<string, (request: StubRequest) => StubResponse> {
    const answer = (request: StubRequest) => this.answer(request);
    return Object.fromEntries(
      ["GET", "POST", "PATCH", "DELETE"].flatMap((method) => [
        [`${method} ${ORIGIN}/*`, answer],
        [`${method} https://firebasestorage.googleapis.com/*`, answer],
      ]),
    );
  }

  once(matches: (request: SeenRequest) => boolean, response: StubResponse): void {
    const answer = (request: SeenRequest) => {
      if (!matches(request)) return null;
      this.answers.splice(this.answers.indexOf(answer), 1);
      return response;
    };
    this.answers.push(answer);
  }

  always(matches: (request: SeenRequest) => boolean, response: StubResponse): void {
    this.answers.push((request) => (matches(request) ? response : null));
  }

  put(name: string, body: string, metadata: Record<string, unknown> = {}): void {
    this.objects.set(name, { body, metadata });
  }

  commands(): string[] {
    return this.seen.filter((request) => request.command !== "").map((request) => request.command);
  }

  private answer(request: StubRequest): StubResponse {
    const headers = Object.fromEntries(
      Object.entries(request.headers).map(([name, value]) => [name.toLowerCase(), value]),
    );
    const { method, url } = request;
    const seen = { method, url, headers, command: headers["x-goog-upload-command"] ?? "", body: request.body ?? "" };
    this.seen.push(seen);
    for (const answer of this.answers) {
      const response = answer(seen);
      if (response) return response;
    }
    if (seen.command === "start") return this.start(seen);
    if (seen.command !== "") return this.upload(seen);
    const [path, query = ""] = url.slice(url.indexOf("/", url.indexOf("/b/") + 3) + 2).split("?");
    if (path === "") return this.list(query);
    return this.object(seen, decodeURIComponent(path.slice(1)), query);
  }

  private start(request: SeenRequest): StubResponse {
    const { name } = JSON.parse(request.body) as { name: string };
    const url = `${ORIGIN}/upload/${this.sessions.size}`;
    this.sessions.set(url, { name, body: "", final: false });
    return { status: 200, headers: { "X-Goog-Upload-Status": "active", "X-Goog-Upload-URL": url }, body: "" };
  }

  private upload(request: SeenRequest): StubResponse {
    const session = this.sessions.get(request.url);
    if (!session) return { status: 404, body: "" };
    if (request.command === "cancel") return { status: 200, body: "" };
    if (request.command === "query") {
      return {
        status: 200,
        headers: {
          "X-Goog-Upload-Status": session.final ? "final" : "active",
          "X-Goog-Upload-Size-Received": String(session.body.length),
        },
        body: "",
      };
    }
    if (Number(request.headers["x-goog-upload-offset"]) !== session.body.length) return { status: 400, body: "" };
    session.body += request.body;
    if (!request.command.includes("finalize")) {
      return { status: 200, headers: { "X-Goog-Upload-Status": "active" }, body: "" };
    }
    session.final = true;
    this.put(session.name, session.body);
    return { status: 200, headers: { "X-Goog-Upload-Status": "final" }, body: this.metadata(session.name) };
  }

  private metadata(name: string): string {
    const object = this.objects.get(name)!;
    return JSON.stringify({ name, bucket: BUCKET, size: String(object.body.length), ...object.metadata });
  }

  private list(query: string): StubResponse {
    const token = /pageToken=([^&]*)/.exec(query)?.[1];
    const most = Number(/maxResults=(\d+)/.exec(query)?.[1] ?? 1000);
    const names = [...this.objects.keys()].sort();
    const from = token === undefined ? 0 : Number(token);
    const size = Math.min(most, 2);
    const items = names.slice(from, from + size).map((name) => ({ name, bucket: BUCKET }));
    const more = from + size < names.length ? { nextPageToken: String(from + size) } : {};
    return { status: 200, body: JSON.stringify({ prefixes: from === 0 ? ["st/inner/"] : [], items, ...more }) };
  }

  private object(request: SeenRequest, name: string, query: string): StubResponse {
    const object = this.objects.get(name);
    if (!object) return { status: 404, body: "" };
    if (request.method === "DELETE") {
      this.objects.delete(name);
      return { status: 204, body: "" };
    }
    if (request.method === "PATCH") {
      Object.assign(object.metadata, JSON.parse(request.body));
      return { status: 200, body: this.metadata(name) };
    }
    if (query !== "alt=media") return { status: 200, body: this.metadata(name) };
    const range = /^bytes=(\d+)-(\d+)$/.exec(request.headers["range"] ?? "");
    if (!range) return { status: 200, body: object.body };
    if (object.body.length === 0) return { status: 416, body: "" };
    return { status: 206, body: object.body.slice(Number(range[1]), Number(range[2]) + 1) };
  }
}
