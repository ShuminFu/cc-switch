import type { ProviderMeta } from "@/types";
import {
  isNonNegativeDecimalString,
  type ProviderLimitStatus,
} from "@/types/usage";

export type SpendLimitPeriod = "day" | "month";
export type SpendLimitLevel = "ok" | "warn" | "exceeded";

export interface SpendLimitSummary {
  period: SpendLimitPeriod;
  /** USD spent in the period (proxied traffic on this device). */
  used: number;
  /** The limit, parsed from the provider meta. */
  limit: number;
  /** The limit as the user entered it (trimmed), for display. */
  limitText: string;
  ratio: number;
  level: SpendLimitLevel;
}

/** Spend-limit form inputs (USD strings; empty = no limit). */
export interface ProviderSpendLimitsConfig {
  daily: string;
  monthly: string;
}

export function spendLimitsFromMeta(
  meta: Pick<ProviderMeta, "limitDailyUsd" | "limitMonthlyUsd"> | undefined,
): ProviderSpendLimitsConfig {
  return {
    daily: meta?.limitDailyUsd ?? "",
    monthly: meta?.limitMonthlyUsd ?? "",
  };
}

/** Usage at or above this share of the limit is shown as a warning. */
export const SPEND_LIMIT_WARN_RATIO = 0.8;

/**
 * Whether a non-empty spend-limit input is valid: a plain non-negative
 * decimal ("5", "12.50") that is greater than zero. Rejects "0", "-1", "abc",
 * "NaN" and "inf".
 */
export function isValidSpendLimit(value: string): boolean {
  const trimmed = value.trim();
  return isNonNegativeDecimalString(trimmed) && Number(trimmed) > 0;
}

/** Parse a stored limit; anything invalid or ≤ 0 means "no limit". */
export function parseSpendLimit(value: unknown): number | null {
  if (typeof value !== "string" || !isValidSpendLimit(value)) return null;
  return Number(value.trim());
}

/** Whether the provider meta has at least one spend limit set. */
export function hasSpendLimits(
  meta: Pick<ProviderMeta, "limitDailyUsd" | "limitMonthlyUsd"> | undefined,
): boolean {
  return Boolean(meta?.limitDailyUsd || meta?.limitMonthlyUsd);
}

function toUsage(value: string | undefined | null): number {
  const n = Number(value);
  return Number.isFinite(n) && n > 0 ? n : 0;
}

/**
 * Summarize a provider's spend against its limits for the card badge.
 *
 * Picks the period with the highest usage ratio (a period the backend flags
 * as exceeded always wins). `warn` means at least 80 % of the limit; `exceeded`
 * follows the backend flags. The limit comes from `meta`, because the backend
 * echoes it rounded to 2 decimals. Returns `null` when no limit is set.
 */
export function summarizeSpendLimit(
  status: ProviderLimitStatus,
  meta: Pick<ProviderMeta, "limitDailyUsd" | "limitMonthlyUsd">,
): SpendLimitSummary | null {
  const candidates: SpendLimitSummary[] = [];

  const add = (
    period: SpendLimitPeriod,
    limitValue: string | undefined,
    usage: string | undefined | null,
    exceeded: boolean,
  ) => {
    const limit = parseSpendLimit(limitValue);
    if (limit === null || typeof limitValue !== "string") return;
    const used = toUsage(usage);
    const ratio = used / limit;
    candidates.push({
      period,
      used,
      limit,
      limitText: limitValue.trim(),
      ratio,
      level: exceeded
        ? "exceeded"
        : ratio >= SPEND_LIMIT_WARN_RATIO
          ? "warn"
          : "ok",
    });
  };

  add("day", meta.limitDailyUsd, status.dailyUsage, status.dailyExceeded);
  add(
    "month",
    meta.limitMonthlyUsd,
    status.monthlyUsage,
    status.monthlyExceeded,
  );

  if (candidates.length === 0) return null;

  return candidates.reduce((best, next) => {
    const bestExceeded = best.level === "exceeded";
    const nextExceeded = next.level === "exceeded";
    if (bestExceeded !== nextExceeded) return nextExceeded ? next : best;
    return next.ratio > best.ratio ? next : best;
  });
}

/** Format a USD amount for the badge ("1.2" -> "1.20"). */
export function formatSpendUsd(value: number): string {
  return value.toFixed(2);
}
