/** Narrow an unknown JSON value to a plain object (arrays and null become `{}`). */
export const asRecord = (value: unknown): Record<string, unknown> =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};

/** True when the value is missing, not a string, or blank. */
export const isBlank = (value: unknown): boolean =>
  typeof value !== "string" || value.trim() === "";
