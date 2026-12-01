/**
 * CO-09: "open in inspector" links from activity events. The activity
 * center requests focus; App opens the usage tab and the dashboard applies
 * the app filter (immediately when mounted, otherwise on mount).
 * UX-09: the tray's "Open request inspector" also selects the Live tab.
 */
export const USAGE_FOCUS_EVENT = "cc-switch:open-usage";

export type UsageDashboardTab =
  | "logs"
  | "providers"
  | "models"
  | "projects"
  | "live"
  | "shadow"
  | "savings";

let pending: string | undefined;
let pendingTab: UsageDashboardTab | undefined;

export interface UsageFocusDetail {
  appType?: string;
  tab?: UsageDashboardTab;
}

export function requestUsageFocus(appType?: string, tab?: UsageDashboardTab) {
  pending = appType;
  pendingTab = tab;
  window.dispatchEvent(
    new CustomEvent<UsageFocusDetail>(USAGE_FOCUS_EVENT, {
      detail: { appType, tab },
    }),
  );
}

/** Consume the app filter requested before the dashboard mounted. */
export function takePendingUsageFocus(): string | undefined {
  const value = pending;
  pending = undefined;
  return value;
}

/** Consume the dashboard tab requested before the dashboard mounted. */
export function takePendingUsageTab(): UsageDashboardTab | undefined {
  const value = pendingTab;
  pendingTab = undefined;
  return value;
}
