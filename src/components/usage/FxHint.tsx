import { useTranslation } from "react-i18next";
import { useFxConfig } from "@/lib/query/usageInsights";
import { convertAmount, isCurrencyCode } from "@/lib/fx";
import { getLocaleFromLanguage } from "./format";

interface FxHintProps {
  amount: number | null | undefined;
  /** Unit reported by the balance adapter (e.g. "CNY"), if any */
  unit?: string | null;
  /** `"<appType>:<providerId>"`, for the provider's billing currency */
  providerKey: string;
}

/**
 * "≈ $1.38" next to a balance in another currency (USE-F5). The billing
 * currency is the adapter's unit when it is a currency code, else the
 * provider's configured billing currency. Renders nothing when no
 * conversion applies or a rate is missing.
 */
export function FxHint({ amount, unit, providerKey }: FxHintProps) {
  const { i18n } = useTranslation();
  const { data: fx } = useFxConfig();
  if (amount == null || !Number.isFinite(amount) || !fx) return null;
  const billing = isCurrencyCode(unit)
    ? unit.trim().toUpperCase()
    : fx.providerCurrencies?.[providerKey];
  const display = (fx.displayCurrency || "USD").toUpperCase();
  if (!billing || billing === display) return null;
  const converted = convertAmount(amount, billing, display, fx);
  if (converted == null) return null;
  const locale = getLocaleFromLanguage(
    i18n?.resolvedLanguage || i18n?.language || "en",
  );
  let text: string;
  try {
    text = new Intl.NumberFormat(locale, {
      style: "currency",
      currency: display,
      maximumFractionDigits: 2,
    }).format(converted);
  } catch {
    text = `${converted.toFixed(2)} ${display}`;
  }
  return (
    <span
      className="text-gray-400 dark:text-gray-500 tabular-nums"
      data-testid="fx-hint"
    >
      ≈ {text}
    </span>
  );
}
