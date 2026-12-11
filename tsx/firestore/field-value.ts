import { invalidArgument } from "./wire";
import { encodeArgument } from "./codec";

type Sentinel =
  | { kind: "deleteField" }
  | { kind: "serverTimestamp" }
  | { kind: "arrayUnion" | "arrayRemove"; elements: unknown[] }
  | { kind: "increment" | "minimum" | "maximum"; operand: number };

function numeric(kind: "increment" | "minimum" | "maximum", operand: number): FieldValue {
  if (typeof operand !== "number") throw invalidArgument(`${kind}() needs a number`);
  return new FieldValue({ kind, operand });
}

export class FieldValue {
  constructor(readonly sentinel: Sentinel) {}

  static delete(): FieldValue {
    return new FieldValue({ kind: "deleteField" });
  }

  static serverTimestamp(): FieldValue {
    return new FieldValue({ kind: "serverTimestamp" });
  }

  static arrayUnion(...elements: unknown[]): FieldValue {
    return new FieldValue({ kind: "arrayUnion", elements });
  }

  static arrayRemove(...elements: unknown[]): FieldValue {
    return new FieldValue({ kind: "arrayRemove", elements });
  }

  static increment(operand: number): FieldValue {
    return numeric("increment", operand);
  }

  static minimum(operand: number): FieldValue {
    return numeric("minimum", operand);
  }

  static maximum(operand: number): FieldValue {
    return numeric("maximum", operand);
  }

  isEqual(other: FieldValue): boolean {
    return other instanceof FieldValue && this.fingerprint() === other.fingerprint();
  }

  private fingerprint(): string {
    const { sentinel } = this;
    const operand = "elements" in sentinel ? sentinel.elements : "operand" in sentinel ? sentinel.operand : null;
    return JSON.stringify([sentinel.kind, encodeArgument(operand)]);
  }
}

export function deleteField(): FieldValue {
  return FieldValue.delete();
}

export function serverTimestamp(): FieldValue {
  return FieldValue.serverTimestamp();
}

export function arrayUnion(...elements: unknown[]): FieldValue {
  return FieldValue.arrayUnion(...elements);
}

export function arrayRemove(...elements: unknown[]): FieldValue {
  return FieldValue.arrayRemove(...elements);
}

export function increment(operand: number): FieldValue {
  return FieldValue.increment(operand);
}
