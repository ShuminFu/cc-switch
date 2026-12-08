/**
 * Pure validation and seeding helpers for the auto-failover settings form
 * (AutoFailoverConfigPanel). Form values are kept as strings so inputs can be
 * cleared completely; only plain integers are accepted.
 */

import type { AppProxyConfig } from "@/types/proxy";

export type FailoverField =
  | "maxRetries"
  | "streamingFirstByteTimeout"
  | "streamingIdleTimeout"
  | "nonStreamingTimeout"
  | "circuitFailureThreshold"
  | "circuitSuccessThreshold"
  | "circuitTimeoutSeconds"
  | "circuitErrorRateThreshold"
  | "circuitMinRequests";

export interface FailoverRange {
  min: number;
  max: number;
  /** 0 is also accepted (e.g. "0 disables the idle timeout"). */
  allowZero?: boolean;
}

/** Raw form input, one string per field. */
export type FailoverForm = Record<FailoverField, string>;

/** Parsed values (`circuitErrorRateThreshold` stays a percentage, 0-100). */
export type FailoverValues = Record<FailoverField, number>;

export interface FailoverValidationResult {
  ok: boolean;
  values: FailoverValues;
  /** The violated range of every invalid field. */
  errors: Partial<Record<FailoverField, FailoverRange>>;
}

export const FAILOVER_FIELD_RANGES: Readonly<
  Record<FailoverField, FailoverRange>
> = {
  maxRetries: { min: 0, max: 10 },
  streamingFirstByteTimeout: { min: 1, max: 120 },
  // 0 disables the idle timeout; otherwise 60-600 s (hint and manual agree).
  streamingIdleTimeout: { min: 60, max: 600, allowZero: true },
  nonStreamingTimeout: { min: 60, max: 1200 },
  circuitFailureThreshold: { min: 1, max: 20 },
  circuitSuccessThreshold: { min: 1, max: 10 },
  circuitTimeoutSeconds: { min: 0, max: 300 },
  circuitErrorRateThreshold: { min: 0, max: 100 },
  circuitMinRequests: { min: 5, max: 100 },
};

export const FAILOVER_FIELDS = Object.keys(
  FAILOVER_FIELD_RANGES,
) as FailoverField[];

/** Parse a plain (optionally negative) integer; anything else is NaN. */
export function parseFailoverInt(value: string): number {
  const trimmed = value.trim();
  if (!/^-?\d+$/.test(trimmed)) return NaN;
  return parseInt(trimmed, 10);
}

export function isWithinFailoverRange(
  value: number,
  range: FailoverRange,
): boolean {
  if (!Number.isInteger(value)) return false;
  if (range.allowZero && value === 0) return true;
  return value >= range.min && value <= range.max;
}

export function validateFailoverForm(
  form: FailoverForm,
): FailoverValidationResult {
  const values = {} as FailoverValues;
  const errors: FailoverValidationResult["errors"] = {};

  for (const field of FAILOVER_FIELDS) {
    const range = FAILOVER_FIELD_RANGES[field];
    const value = parseFailoverInt(form[field] ?? "");
    values[field] = value;
    if (!isWithinFailoverRange(value, range)) {
      errors[field] = range;
    }
  }

  return { ok: Object.keys(errors).length === 0, values, errors };
}

/** Form strings of a stored config (`circuitErrorRateThreshold` as a percentage). */
export function failoverFormFromConfig(config: AppProxyConfig): FailoverForm {
  return {
    maxRetries: String(config.maxRetries),
    streamingFirstByteTimeout: String(config.streamingFirstByteTimeout),
    streamingIdleTimeout: String(config.streamingIdleTimeout),
    nonStreamingTimeout: String(config.nonStreamingTimeout),
    circuitFailureThreshold: String(config.circuitFailureThreshold),
    circuitSuccessThreshold: String(config.circuitSuccessThreshold),
    circuitTimeoutSeconds: String(config.circuitTimeoutSeconds),
    circuitErrorRateThreshold: String(
      Math.round(config.circuitErrorRateThreshold * 100),
    ),
    circuitMinRequests: String(config.circuitMinRequests),
  };
}

/** Form strings of parsed values (e.g. the values a save just stored). */
export function failoverFormFromValues(values: FailoverValues): FailoverForm {
  const form = {} as FailoverForm;
  for (const field of FAILOVER_FIELDS) {
    form[field] = String(values[field]);
  }
  return form;
}

export function sameFailoverForm(a: FailoverForm, b: FailoverForm): boolean {
  return FAILOVER_FIELDS.every((field) => a[field] === b[field]);
}

/**
 * Applies a server-side change to the form without losing unsaved edits.
 *
 * A field takes the new server value only while it still holds the value the
 * form was last seeded with (`seeded`), i.e. the user has not edited it.
 * Returns the merged form (the same object when nothing changed) and the
 * fields that took a new server value.
 */
export function syncUneditedFailoverFields(
  form: FailoverForm,
  seeded: FailoverForm,
  next: FailoverForm,
): { form: FailoverForm; synced: FailoverField[] } {
  const synced = FAILOVER_FIELDS.filter(
    (field) => form[field] === seeded[field] && form[field] !== next[field],
  );
  if (synced.length === 0) return { form, synced };
  const merged = { ...form };
  for (const field of synced) {
    merged[field] = next[field];
  }
  return { form: merged, synced };
}
