// Structural JSON value types shared by config editors and utilities.

export type JsonPrimitive = string | number | boolean | null;

export type JsonValue =
  | JsonPrimitive
  | JsonValue[]
  | { [key: string]: JsonValue };

export type JsonObject = { [key: string]: JsonValue };

/** A parsed object whose values have not been validated yet. */
export type UnknownRecord = Record<string, unknown>;

/** True for plain `{}` objects (not arrays, dates, class instances, null). */
export const isPlainObject = (value: unknown): value is UnknownRecord =>
  Object.prototype.toString.call(value) === "[object Object]";

/** Returns `value` as a record when it is a plain object, otherwise undefined. */
export const asRecord = (value: unknown): UnknownRecord | undefined =>
  isPlainObject(value) ? value : undefined;
