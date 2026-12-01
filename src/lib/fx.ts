/**
 * Display-currency helpers (USE-F5). Stored costs are USD; these only
 * convert for display. Rates are "units of currency per 1 USD".
 */
import type { FxConfig } from "@/lib/api/bindings/usage_insights";

export type { FxConfig };

export const BASE_CURRENCY = "USD";

/** Currencies offered in the picker (others can still be typed in). */
export const CURRENCY_OPTIONS = [
  "USD",
  "CNY",
  "EUR",
  "GBP",
  "JPY",
  "HKD",
  "TWD",
  "KRW",
] as const;

export function rateFor(
  fx: Pick<FxConfig, "rates"> | undefined,
  code: string,
): number | undefined {
  const upper = code.toUpperCase();
  if (upper === BASE_CURRENCY) return 1;
  const rate = fx?.rates?.[upper];
  return typeof rate === "number" && Number.isFinite(rate) && rate > 0
    ? rate
    : undefined;
}

/** Convert between two currencies through USD; undefined when a rate is missing. */
export function convertAmount(
  amount: number,
  from: string,
  to: string,
  fx: Pick<FxConfig, "rates"> | undefined,
): number | undefined {
  const fromRate = rateFor(fx, from);
  const toRate = rateFor(fx, to);
  if (fromRate == null || toRate == null) return undefined;
  return (amount / fromRate) * toRate;
}

/** Whether `unit` looks like an ISO 4217 code. */
export function isCurrencyCode(
  unit: string | null | undefined,
): unit is string {
  return !!unit && /^[A-Za-z]{3}$/.test(unit.trim());
}

/**
 * Format a USD amount in the display currency. Falls back to USD when the
 * display currency has no rate, so a number is never shown with the wrong
 * symbol.
 */
export function formatMoney(
  usd: number,
  digits: number,
  fx: Pick<FxConfig, "displayCurrency" | "rates"> | undefined,
  locale: string = "en-US",
): string {
  const target = (fx?.displayCurrency || BASE_CURRENCY).toUpperCase();
  const converted = convertAmount(usd, BASE_CURRENCY, target, fx);
  if (target === BASE_CURRENCY || converted == null) {
    return `$${usd.toFixed(digits)}`;
  }
  try {
    return new Intl.NumberFormat(locale, {
      style: "currency",
      currency: target,
      minimumFractionDigits: digits,
      maximumFractionDigits: digits,
    }).format(converted);
  } catch {
    return `${converted.toFixed(digits)} ${target}`;
  }
}

/**
 * The currency amounts are actually shown in: the display currency when it
 * has a rate, otherwise USD (same fallback as `formatMoney`).
 */
export function effectiveDisplayCurrency(
  fx: Pick<FxConfig, "displayCurrency" | "rates"> | undefined,
): string {
  const target = (fx?.displayCurrency || BASE_CURRENCY).toUpperCase();
  return rateFor(fx, target) == null ? BASE_CURRENCY : target;
}

/**
 * Format an amount that is already in `currency` (e.g. a chart value that was
 * converted up front, or an axis tick). USD keeps the `$1.23` style used
 * elsewhere in the dashboard.
 */
export function formatCurrencyAmount(
  amount: number,
  currency: string,
  digits: number,
  locale: string = "en-US",
): string {
  const code = currency.toUpperCase();
  if (code === BASE_CURRENCY) return `$${amount.toFixed(digits)}`;
  try {
    return new Intl.NumberFormat(locale, {
      style: "currency",
      currency: code,
      minimumFractionDigits: digits,
      maximumFractionDigits: digits,
    }).format(amount);
  } catch {
    return `${amount.toFixed(digits)} ${code}`;
  }
}
