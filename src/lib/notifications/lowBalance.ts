/**
 * The backend's `low-balance` event (CCS-1307): a provider's polled balance
 * fell below its routing threshold. Shown as an in-app toast and, when
 * enabled, as a desktop notification.
 */
import type { TFunction } from "i18next";
import type { LowBalanceAlert } from "@/types/generated/ipc";
import type { EventName } from "@/lib/safeListen";

export const LOW_BALANCE_EVENT = "low-balance" satisfies EventName;

export type { LowBalanceAlert };

/** Duplicate-suppression key: one notification per provider crossing. */
export function lowBalanceKey(alert: LowBalanceAlert): string {
  return `low-balance:${alert.app}:${alert.providerId}`;
}

const amount = (value: number, unit?: string | null) =>
  `${Number.isFinite(value) ? value.toFixed(2) : String(value)}${unit ? ` ${unit}` : ""}`;

/** Title and body of the alert. */
export function lowBalanceMessage(
  alert: LowBalanceAlert,
  t: TFunction,
): { title: string; body: string } {
  const body = t("notifications.lowBalance.body", {
    provider: alert.providerName || alert.providerId,
    app: t(`apps.${alert.app}`),
    remaining: amount(alert.remaining, alert.unit),
    threshold: amount(alert.threshold, alert.unit),
  });
  const action =
    alert.action === "block"
      ? t("notifications.lowBalance.blocked")
      : t("notifications.lowBalance.demoted");
  return {
    title: t("notifications.lowBalance.title"),
    body: `${body} ${action}`,
  };
}
