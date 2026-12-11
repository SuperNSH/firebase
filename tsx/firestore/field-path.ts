import { invalidArgument } from "./wire";

const SIMPLE = /^[A-Za-z_][A-Za-z0-9_]*$/;
const DOCUMENT_ID_SEGMENT = "__name__";

function quoted(segment: string): string {
  if (!SIMPLE.test(segment)) return segment;
  return `\`${segment.replace(/[\\`]/g, (char) => `\\${char}`)}\``;
}

export class FieldPath {
  readonly segments: readonly string[];

  constructor(...segments: string[]) {
    if (segments.length === 0) throw invalidArgument("a FieldPath needs at least one segment");
    for (const segment of segments) {
      if (typeof segment !== "string" || segment === "") {
        throw invalidArgument("a FieldPath segment must be a string that is not empty");
      }
    }
    this.segments = segments;
  }

  static documentId(): FieldPath {
    return new FieldPath(DOCUMENT_ID_SEGMENT);
  }

  static fromString(path: string): FieldPath {
    if (typeof path !== "string" || path === "") throw invalidArgument("the field path is empty");
    if (/[~*/[\]]/.test(path)) {
      throw invalidArgument(`the field path \`${path}\` has one of ~ * / [ ]; use a FieldPath`);
    }
    const segments = path.split(".");
    if (segments.includes("")) {
      throw invalidArgument(`the field path \`${path}\` begins or ends with a dot, or has two together`);
    }
    return new FieldPath(...segments);
  }

  static of(path: string | FieldPath): FieldPath {
    return path instanceof FieldPath ? path : FieldPath.fromString(path);
  }

  get isDocumentId(): boolean {
    return this.segments.length === 1 && this.segments[0] === DOCUMENT_ID_SEGMENT;
  }

  child(segment: string): FieldPath {
    return new FieldPath(...this.segments, segment);
  }

  covers(other: FieldPath): boolean {
    return this.segments.every((segment, index) => segment === other.segments[index]);
  }

  isEqual(other: FieldPath): boolean {
    return other instanceof FieldPath && this.toString() === other.toString();
  }

  toString(): string {
    return this.segments.map(quoted).join(".");
  }
}

export function documentId(): FieldPath {
  return FieldPath.documentId();
}
