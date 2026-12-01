import { useCallback, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useFxConfig } from "@/lib/query/usageInsights";
import {
  BASE_CURRENCY,
  convertAmount,
  effectiveDisplayCurrency,
  formatCurrencyAmount,
  formatMoney,
} from "@/lib/fx";
import { getLocaleFromLanguage, parseFiniteNumber } from "./format";

function useUsageLocale(): string {
  const { i18n } = useTranslation();
  return getLocaleFromLanguage(
    i18n?.resolvedLanguage || i18n?.language || "en",
  );
}

/**
 * Formatter for USD amounts in the user's display currency (USE-F5).
 * Stored values are always USD; this is display-only and falls back to USD
 * when the display currency has no rate.
 */
export function useMoneyFormatter() {
  const { data: fx } = useFxConfig();
  const locale = useUsageLocale();
  return useCallback(
    (usd: unknown, digits: number = 2, fallback: string = "--") => {
      const value = parseFiniteNumber(usd);
      if (value == null) return fallback;
      return formatMoney(value, digits, fx, locale);
    },
    [fx, locale],
  );
}

/**
 * For charts: convert USD values into the display currency up front (so the
 * axis scale is in that currency) and format the converted values.
 */
export function useDisplayCurrency() {
  const { data: fx } = useFxConfig();
  const locale = useUsageLocale();
  return useMemo(() => {
    const currency = effectiveDisplayCurrency(fx);
    return {
      currency,
      /** USD → display currency (identity when it falls back to USD). */
      convert: (usd: number): number =>
        currency === BASE_CURRENCY
          ? usd
          : (convertAmount(usd, BASE_CURRENCY, currency, fx) ?? usd),
      /** Format an amount that is already in the display currency. */
      format: (amount: number, digits: number = 2): string =>
        formatCurrencyAmount(amount, currency, digits, locale),
    };
  }, [fx, locale]);
}
