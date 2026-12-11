import { FirebaseError } from "../core/error";

export class FunctionsError extends FirebaseError {
  constructor(code: string, message: string, details?: unknown) {
    super(code, message, undefined, details ?? null);
    this.name = "FunctionsError";
  }
}
