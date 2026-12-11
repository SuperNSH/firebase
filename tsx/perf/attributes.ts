import { CODES, FirebaseError } from "../core";

const MAX_ATTRIBUTES = 5;
const MAX_NAME = 40;
const MAX_VALUE = 100;

export function invalid(message: string): FirebaseError {
  return new FirebaseError(CODES.invalidArgument, message);
}

export class Attributes {
  private readonly values = new Map<string, string>();

  put(name: string, value: string): void {
    if (typeof name !== "string" || name === "" || name.length > MAX_NAME) {
      throw invalid("an attribute name has 1 to 40 characters");
    }
    if (typeof value !== "string" || value.length > MAX_VALUE) {
      throw invalid("an attribute value has at most 100 characters");
    }
    if (!this.values.has(name) && this.values.size >= MAX_ATTRIBUTES) {
      throw invalid("a trace or metric has at most 5 attributes");
    }
    this.values.set(name, value);
  }

  get(name: string): string | undefined {
    return this.values.get(name);
  }

  all(): Record<string, string> {
    return Object.fromEntries(this.values);
  }

  remove(name: string): void {
    this.values.delete(name);
  }
}
