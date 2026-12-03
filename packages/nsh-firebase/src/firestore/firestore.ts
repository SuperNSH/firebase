import type { FirebaseApp } from "../core/app";
import { requestText, type FirebaseRequestInit, type FirebaseResponse } from "../core/http";
import {
  ADD_DOC,
  DELETE_DOC,
  EMULATOR_BASE,
  GET_DOC,
  RUN_QUERY,
  SET_DOC,
  collectionUrl,
  documentUrl,
  docsFromRunQuery,
  encodeFields,
  ensureOk,
  invalidResponse,
  leafPaths,
  mergeMaskQuery,
  parseBody,
  queryDocFrom,
  runQueryPlan,
  snapshotFrom,
  splitCollectionPath,
  splitDocPath,
  documentsBase,
  type DocSnapshot,
  type FirestoreQuery,
  type Json,
  type QueryDoc,
} from "./wire";

export class Firestore {
  readonly restBase: string;
  private authToken: string | null = null;

  constructor(readonly app: FirebaseApp, restBase: string = EMULATOR_BASE) {
    this.restBase = restBase;
  }

  setAuthToken(token: string | null): void {
    this.authToken = token;
  }

  async getDoc(path: string): Promise<DocSnapshot> {
    splitDocPath(path);
    if (this.native) {
      const reply = await this.call(GET_DOC, { path });
      const exists = reply?.exists;
      if (typeof exists !== "boolean") {
        throw invalidResponse("`firebase.firestore.getDoc` answered without `exists`");
      }
      if (!exists) return { exists: false, data: null };
      const data = reply.data;
      if (data === undefined || data === null || typeof data !== "object" || Array.isArray(data)) {
        throw invalidResponse("`firebase.firestore.getDoc` answered without `data`");
      }
      return { exists: true, data: data as Record<string, Json> };
    }
    const response = await this.send(this.documentsUrl(path), { method: "GET" });
    if (response.status === 404) return { exists: false, data: null };
    return snapshotFrom(parseBody(ensureOk(response).text));
  }

  async setDoc(path: string, data: Record<string, Json>, merge?: boolean): Promise<void> {
    const fields = encodeFields(data);
    const mask = merge ? leafPaths(data) : null;
    if (this.native) {
      const args: Record<string, unknown> = { path, data };
      if (merge) args.merge = true;
      await this.call(SET_DOC, args);
      return;
    }
    let url = this.documentsUrl(path);
    if (mask) url += `?${mergeMaskQuery(mask)}`;
    ensureOk(
      await this.send(url, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ fields }),
      }),
    );
  }

  async addDoc(collectionPath: string, data: Record<string, Json>): Promise<string> {
    splitCollectionPath(collectionPath);
    const fields = encodeFields(data);
    if (this.native) {
      const reply = await this.call(ADD_DOC, { collectionPath, data });
      const id = reply?.id;
      if (typeof id !== "string" || id === "") {
        throw invalidResponse("`firebase.firestore.addDoc` answered without an `id`");
      }
      return id;
    }
    const response = await this.send(collectionUrl(this.root(), collectionPath), {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ fields }),
    });
    return queryDocFrom(parseBody(ensureOk(response).text)).id;
  }

  async deleteDoc(path: string): Promise<void> {
    splitDocPath(path);
    if (this.native) {
      await this.call(DELETE_DOC, { path });
      return;
    }
    const response = await this.send(this.documentsUrl(path), { method: "DELETE" });
    if (response.status === 404) return;
    ensureOk(response);
  }

  async runQuery(query: FirestoreQuery): Promise<QueryDoc[]> {
    const plan = runQueryPlan(this.restBase, this.app.options.projectId, query);
    if (this.native) {
      const reply = await this.call(RUN_QUERY, plan.nativeArgs);
      const docs = reply?.docs;
      if (!Array.isArray(docs)) {
        throw invalidResponse("`firebase.firestore.runQuery` answered without `docs`");
      }
      return docs.map((doc) => {
        const entry = (typeof doc === "object" && doc !== null ? doc : {}) as Record<
          string,
          unknown
        >;
        const id = entry.id;
        if (typeof id !== "string" || id === "") {
          throw invalidResponse("a `docs` entry answered without an `id`");
        }
        return { id, data: (entry.data ?? null) as Record<string, Json> };
      });
    }
    const response = await this.send(plan.url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(plan.body),
    });
    return docsFromRunQuery(ensureOk(response).text);
  }

  private get native(): boolean {
    return this.app.tier.kind === "native";
  }

  private root(): string {
    return documentsBase(this.restBase, this.app.options.projectId);
  }

  private documentsUrl(path: string): string {
    return documentUrl(this.root(), path);
  }

  private async call(name: string, args: unknown): Promise<Record<string, unknown> | null> {
    const reply = await this.app.tier.call(name, args);
    return typeof reply === "object" && reply !== null ? (reply as Record<string, unknown>) : null;
  }

  private send(url: string, init: FirebaseRequestInit): Promise<FirebaseResponse> {
    const headers: Record<string, string> = { ...init.headers };
    const token = this.authToken;
    if (token) headers.Authorization = `Bearer ${token}`;
    return requestText(url, { ...init, headers });
  }
}

export interface FirestoreSettings {
  restBase?: string;
}

export function firestore(app: FirebaseApp, settings?: FirestoreSettings): Firestore {
  return new Firestore(app, settings?.restBase ?? EMULATOR_BASE);
}
