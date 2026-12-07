/**
 * Pure validation for the auto-failover settings form
 * (AutoFailoverConfigPanel). Form values are kept as strings so inputs can be
 * cleared completely; only plain integers are accepted.
 */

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
