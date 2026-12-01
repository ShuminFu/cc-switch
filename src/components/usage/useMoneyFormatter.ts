import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { useFxConfig } from "@/lib/query/usageInsights";
import { formatMoney } from "@/lib/fx";
import { getLocaleFromLanguage, parseFiniteNumber } from "./format";

/**
 * Formatter for USD amounts in the user's display currency (USE-F5).
 * Stored values are always USD; this is display-only and falls back to USD
 * when the display currency has no rate.
 */
export function useMoneyFormatter() {
  const { i18n } = useTranslation();
  const { data: fx } = useFxConfig();
  const locale = getLocaleFromLanguage(
    i18n?.resolvedLanguage || i18n?.language || "en",
  );
  return useCallback(
    (usd: unknown, digits: number = 2, fallback: string = "--") => {
      const value = parseFiniteNumber(usd);
      if (value == null) return fallback;
      return formatMoney(value, digits, fx, locale);
    },
    [fx, locale],
  );
}
