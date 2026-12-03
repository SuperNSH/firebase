import { signal, type Signal } from "nsh";
import { FirebaseError, toFirebaseError } from "../core/error";
import {
  CANCELED,
  CHUNK_SIZE,
  RETRY_LIMIT_EXCEEDED,
  SERVER_FILE_WRONG_SIZE,
  mapStatusError as mapStatusErrorOf,
  parseObjectMetadata,
  type ObjectMetadata,
} from "./wire";

const PAUSED = "storage/paused";

export type UploadState = "paused" | "running" | "done" | "error";

export interface UploadProgress {
  bytesTransferred: number;
  totalBytes: number;
  state: UploadState;
}

export interface UploadAuth {
  (): string | null;
}

export interface UploadJob {
  startUrl: string;
  path: string;
  startBody: string;
  startContentType: string;
  sessionUrl: string | null;
  bytes: Uint8Array;
  auth: UploadAuth | null;
}

export class UploadTask {
  readonly progress: Signal<UploadProgress>;
  readonly result: Promise<ObjectMetadata>;

  private paused = false;
  private cancelled = false;
  private readonly job: UploadJob;
  private ended = false;
  private resolveResult!: (metadata: ObjectMetadata) => void;
  private rejectResult!: (error: FirebaseError) => void;

  constructor(job: UploadJob, totalBytes: number) {
    this.progress = signal({ bytesTransferred: 0, totalBytes, state: "running" });
    this.job = job;
    this.result = new Promise((resolve, reject) => {
      this.resolveResult = resolve;
      this.rejectResult = reject;
    });
    this.result.catch(() => {});
    void this.run();
  }

  get sessionUrl(): string | null {
    return this.job.sessionUrl;
  }

  pause(): void {
    if (this.progress().state !== "running") return;
    this.paused = true;
  }

  resume(): void {
    if (this.progress().state !== "paused") return;
    this.paused = false;
    this.setProgress(this.progress().bytesTransferred, "running");
    void this.run();
  }

  cancel(): void {
    this.cancelled = true;
    if (this.progress().state === "paused") {
      this.end(new FirebaseError(CANCELED, "the upload was canceled"));
    }
  }

  private async run(): Promise<void> {
    this.setRunning(this.progress().bytesTransferred);
    try {
      this.end(await this.runSession());
    } catch (thrown) {
      const error = toFirebaseError(thrown);
      if (error.code === PAUSED && this.paused) {
        this.setProgress(this.progress().bytesTransferred, "paused");
        return;
      }
      this.end(error);
    }
  }

  private async runSession(): Promise<ObjectMetadata> {
    const total = this.progress().totalBytes;
    const path = this.job.path;
    const ensureOk = async (response: Response): Promise<void> => {
      if (response.ok) return;
      let body = "";
      try {
        body = await response.text();
      } catch {
      }
      throw mapStatusErrorOf(response.status, path, body);
    };
    let session = this.job.sessionUrl;
    if (session === null) {
      const response = await this.request(this.job.startUrl, {
        method: "POST",
        headers: {
          "X-Goog-Upload-Protocol": "resumable",
          "X-Goog-Upload-Command": "start",
          "X-Goog-Upload-Header-Content-Length": String(total),
          "X-Goog-Upload-Header-Content-Type": this.job.startContentType,
          "Content-Type": "application/json; charset=utf-8",
        },
        body: this.job.startBody,
      });
      await ensureOk(response);
      checkUploadStatus(response, ["active"]);
      session = response.headers.get("X-Goog-Upload-URL");
      if (!session) {
        throw new FirebaseError(
          RETRY_LIMIT_EXCEEDED,
          "the start response has no X-Goog-Upload-URL",
        );
      }
      this.job.sessionUrl = session;
    }

    const query = await this.request(session, {
      method: "POST",
      headers: { "X-Goog-Upload-Command": "query" },
    });
    await ensureOk(query);
    const queryStatus = checkUploadStatus(query, ["active", "final"]);
    const rawSize = query.headers.get("X-Goog-Upload-Size-Received");
    const sizeReceived = rawSize === null || rawSize === "" ? NaN : Number(rawSize);
    if (!Number.isFinite(sizeReceived)) {
      throw new FirebaseError(
        RETRY_LIMIT_EXCEEDED,
        "the query response has no X-Goog-Upload-Size-Received",
      );
    }
    if (sizeReceived > total) {
      throw new FirebaseError(
        SERVER_FILE_WRONG_SIZE,
        `the session holds ${sizeReceived} bytes, more than the ${total} to upload`,
      );
    }
    if (queryStatus === "final" && sizeReceived !== total) {
      throw new FirebaseError(
        SERVER_FILE_WRONG_SIZE,
        `the session finalized at ${sizeReceived} bytes, not the ${total} to upload`,
      );
    }
    this.setRunning(sizeReceived);

    let offset = sizeReceived;
    while (offset < total) {
      if (this.cancelled) {
        throw new FirebaseError(CANCELED, "the upload was canceled");
      }
      if (this.paused) {
        throw new FirebaseError(PAUSED, "the upload is paused; resume() continues it");
      }
      const end = Math.min(offset + CHUNK_SIZE, total);
      const command = end === total ? "upload, finalize" : "upload";
      const response = await this.request(session, {
        method: "POST",
        headers: {
          "X-Goog-Upload-Command": command,
          "X-Goog-Upload-Offset": String(offset),
          "Content-Type": "application/octet-stream",
        },
        body: this.job.bytes.slice(offset, end),
      });
      await ensureOk(response);
      const status = checkUploadStatus(response, ["active", "final"]);
      offset = end;
      if (status === "final") {
        return parseObjectMetadata(await response.json());
      }
      this.transferred(offset);
    }

    if (this.cancelled) {
      throw new FirebaseError(CANCELED, "the upload was canceled");
    }
    const finalize = await this.request(session, {
      method: "POST",
      headers: {
        "X-Goog-Upload-Command": "finalize",
        "X-Goog-Upload-Offset": String(offset),
        "Content-Type": "application/octet-stream",
      },
    });
    await ensureOk(finalize);
    checkUploadStatus(finalize, ["final"]);
    return parseObjectMetadata(await finalize.json());
  }

  private async request(url: string, init: RequestInit): Promise<Response> {
    const headers = { ...(init.headers as Record<string, string>) };
    const token = this.job.auth?.();
    if (token) headers["Authorization"] = `Firebase ${token}`;
    try {
      return await fetch(url, { ...init, headers });
    } catch (thrown) {
      throw toFirebaseError(thrown);
    }
  }

  private setProgress(bytesTransferred: number, state: UploadState): void {
    const current = this.progress();
    if (current.bytesTransferred === bytesTransferred && current.state === state) {
      return;
    }
    this.progress.set({
      bytesTransferred,
      totalBytes: current.totalBytes,
      state,
    });
  }

  private setRunning(bytesTransferred: number): void {
    this.setProgress(bytesTransferred, "running");
  }

  private transferred(bytesTransferred: number): void {
    if (this.progress().state === "running") {
      this.setProgress(bytesTransferred, "running");
    }
  }

  private end(outcome: ObjectMetadata | FirebaseError): void {
    if (this.ended) return;
    this.ended = true;
    const failed = outcome instanceof FirebaseError;
    const snapshot = this.progress();
    this.progress.set({
      bytesTransferred: failed ? snapshot.bytesTransferred : snapshot.totalBytes,
      totalBytes: snapshot.totalBytes,
      state: failed ? "error" : "done",
    });
    if (outcome instanceof FirebaseError) {
      this.rejectResult(outcome);
    } else {
      this.resolveResult(outcome);
    }
  }
}

function checkUploadStatus(response: Response, allowed: string[]): string {
  const status = response.headers.get("X-Goog-Upload-Status");
  if (!status || !allowed.includes(status)) {
    throw new FirebaseError(
      RETRY_LIMIT_EXCEEDED,
      `the upload status is ${status ?? "missing"}, not one of ${allowed.join("/")}`,
    );
  }
  return status;
}
