import { SchemaType } from "./enums";
import { AIError, AIErrorCode } from "./error";

export interface SchemaParams {
  format?: string;
  description?: string;
  title?: string;
  nullable?: boolean;
  example?: unknown;
  enum?: string[];
  minItems?: number;
  maxItems?: number;
  minimum?: number;
  maximum?: number;
  propertyOrdering?: string[];
}

export interface SchemaRequest extends SchemaParams {
  type?: SchemaType;
  items?: SchemaRequest;
  properties?: Record<string, SchemaRequest>;
  anyOf?: SchemaRequest[];
  required?: string[];
  [key: string]: unknown;
}

export interface ObjectSchemaRequest extends SchemaRequest {
  type: "object";
}

function requiredOf(properties: Record<string, unknown>, optional: string[]): string[] {
  const unknown = optional.find((name) => !Object.hasOwn(properties, name));
  if (unknown !== undefined) {
    throw new AIError(AIErrorCode.INVALID_SCHEMA, `the optional property "${unknown}" does not exist`);
  }
  return Object.keys(properties).filter((name) => !optional.includes(name));
}

function mapValues<T, R>(values: Record<string, T>, map: (value: T) => R): Record<string, R> {
  return Object.fromEntries(Object.entries(values).map(([name, value]) => [name, map(value)]));
}

export abstract class Schema {
  readonly type: SchemaType | undefined;
  readonly nullable: boolean;
  protected readonly params: SchemaParams;

  constructor(type: SchemaType | undefined, params: SchemaParams = {}) {
    this.type = type;
    this.nullable = Boolean(params.nullable);
    this.params = params;
  }

  get description(): string | undefined {
    return this.params.description;
  }

  get format(): string | undefined {
    return this.params.format;
  }

  toJSON(): SchemaRequest {
    const { optionalProperties: _, ...params } = this.params as SchemaParams & { optionalProperties?: string[] };
    return { ...params, ...(this.type ? { type: this.type } : {}), nullable: this.nullable };
  }

  static array(params: SchemaParams & { items: Schema }): ArraySchema {
    return new ArraySchema(params, params.items);
  }

  static object(
    params: SchemaParams & { properties: Record<string, Schema>; optionalProperties?: string[] },
  ): ObjectSchema {
    return new ObjectSchema(params, params.properties, params.optionalProperties);
  }

  static string(params?: SchemaParams): StringSchema {
    return new StringSchema(params);
  }

  static enumString(params: SchemaParams & { enum: string[] }): StringSchema {
    return new StringSchema(params, params.enum);
  }

  static integer(params?: SchemaParams): IntegerSchema {
    return new IntegerSchema(params);
  }

  static number(params?: SchemaParams): NumberSchema {
    return new NumberSchema(params);
  }

  static boolean(params?: SchemaParams): BooleanSchema {
    return new BooleanSchema(params);
  }

  static anyOf(params: SchemaParams & { anyOf: Schema[] }): AnyOfSchema {
    return new AnyOfSchema(params);
  }
}

export type TypedSchema =
  | IntegerSchema
  | NumberSchema
  | StringSchema
  | BooleanSchema
  | ObjectSchema
  | ArraySchema
  | AnyOfSchema;

export class IntegerSchema extends Schema {
  constructor(params?: SchemaParams) {
    super(SchemaType.INTEGER, params);
  }
}

export class NumberSchema extends Schema {
  constructor(params?: SchemaParams) {
    super(SchemaType.NUMBER, params);
  }
}

export class BooleanSchema extends Schema {
  constructor(params?: SchemaParams) {
    super(SchemaType.BOOLEAN, params);
  }
}

export class StringSchema extends Schema {
  readonly enum: string[] | undefined;

  constructor(params?: SchemaParams, enumValues?: string[]) {
    super(SchemaType.STRING, params);
    this.enum = enumValues ?? params?.enum;
  }

  toJSON(): SchemaRequest {
    return this.enum ? { ...super.toJSON(), enum: this.enum } : super.toJSON();
  }
}

export class ArraySchema extends Schema {
  constructor(
    params: SchemaParams,
    readonly items: Schema,
  ) {
    super(SchemaType.ARRAY, params);
  }

  toJSON(): SchemaRequest {
    return { ...super.toJSON(), items: this.items.toJSON() };
  }
}

export class ObjectSchema extends Schema {
  constructor(
    params: SchemaParams,
    readonly properties: Record<string, Schema>,
    readonly optionalProperties: string[] = [],
  ) {
    super(SchemaType.OBJECT, params);
  }

  toJSON(): ObjectSchemaRequest {
    const required = requiredOf(this.properties, this.optionalProperties);
    return {
      ...super.toJSON(),
      properties: mapValues(this.properties, (schema) => schema.toJSON()),
      ...(required.length > 0 ? { required } : {}),
    } as ObjectSchemaRequest;
  }
}

export class AnyOfSchema extends Schema {
  readonly anyOf: Schema[];

  constructor(params: SchemaParams & { anyOf: Schema[] }) {
    if (params.anyOf.length === 0) throw new AIError(AIErrorCode.INVALID_SCHEMA, "anyOf must not be empty");
    super(undefined, params);
    this.anyOf = params.anyOf;
  }

  toJSON(): SchemaRequest {
    return { ...super.toJSON(), anyOf: this.anyOf.map((schema) => schema.toJSON()) };
  }
}

export type JSONSchemaRequest = Record<string, unknown>;

export interface JSONSchemaParams {
  description?: string;
  title?: string;
  nullable?: boolean;
  format?: string;
  minimum?: number;
  maximum?: number;
  minItems?: number;
  maxItems?: number;
  enum?: string[];
  $defs?: Record<string, JSONSchema>;
}

export class JSONSchema {
  private constructor(private readonly request: JSONSchemaRequest) {}

  toJSON(): JSONSchemaRequest {
    return this.request;
  }

  private static typed(type: SchemaType, params: JSONSchemaParams = {}, more: JSONSchemaRequest = {}): JSONSchema {
    const { nullable, $defs, ...rest } = params;
    return new JSONSchema({
      type: nullable ? [type, "null"] : type,
      ...rest,
      ...($defs ? { $defs: mapValues($defs, (schema) => schema.toJSON()) } : {}),
      ...more,
    });
  }

  static string(params?: JSONSchemaParams): JSONSchema {
    return JSONSchema.typed(SchemaType.STRING, params);
  }

  static enumString(params: JSONSchemaParams & { enum: string[] }): JSONSchema {
    return JSONSchema.typed(SchemaType.STRING, { format: "enum", ...params });
  }

  static integer(params?: JSONSchemaParams): JSONSchema {
    return JSONSchema.typed(SchemaType.INTEGER, params);
  }

  static number(params?: JSONSchemaParams): JSONSchema {
    return JSONSchema.typed(SchemaType.NUMBER, params);
  }

  static boolean(params?: JSONSchemaParams): JSONSchema {
    return JSONSchema.typed(SchemaType.BOOLEAN, params);
  }

  static array({ items, ...params }: JSONSchemaParams & { items: JSONSchema }): JSONSchema {
    return JSONSchema.typed(SchemaType.ARRAY, params, { items: items.toJSON() });
  }

  static object({
    properties,
    optionalProperties = [],
    ...params
  }: JSONSchemaParams & { properties: Record<string, JSONSchema>; optionalProperties?: string[] }): JSONSchema {
    return JSONSchema.typed(SchemaType.OBJECT, params, {
      properties: mapValues(properties, (schema) => schema.toJSON()),
      required: requiredOf(properties, optionalProperties),
    });
  }

  static anyOf(schemas: JSONSchema[]): JSONSchema {
    if (schemas.length === 0) throw new AIError(AIErrorCode.INVALID_SCHEMA, "anyOf must not be empty");
    return new JSONSchema({ anyOf: schemas.map((schema) => schema.toJSON()) });
  }

  static ref(ref: string): JSONSchema {
    return new JSONSchema({ $ref: ref });
  }
}
