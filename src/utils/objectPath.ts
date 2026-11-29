/**
 * Small helpers for reading untyped JSON (provider settingsConfig, parsed
 * TOML) without `any` (CCS-214).
 */

export type JsonObject = Record<string, unknown>;

export const isPlainObject = (value: unknown): value is JsonObject =>
  Object.prototype.toString.call(value) === "[object Object]";

/** Read a nested value; undefined as soon as a step is not a plain object. */
export const getIn = (value: unknown, ...keys: string[]): unknown =>
  keys.reduce<unknown>(
    (acc, key) => (isPlainObject(acc) ? acc[key] : undefined),
    value,
  );

/** Like {@link getIn} but only returns strings. */
export const getString = (
  value: unknown,
  ...keys: string[]
): string | undefined => {
  const found = getIn(value, ...keys);
  return typeof found === "string" ? found : undefined;
};

/** Nested plain object at the path, or an empty object. */
export const getObject = (value: unknown, ...keys: string[]): JsonObject => {
  const found = getIn(value, ...keys);
  return isPlainObject(found) ? found : {};
};
