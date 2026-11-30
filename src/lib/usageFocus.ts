/**
 * CO-09: "open in inspector" links from activity events. The activity
 * center requests focus; App opens the usage tab and the dashboard applies
 * the app filter (immediately when mounted, otherwise on mount).
 */
export const USAGE_FOCUS_EVENT = "cc-switch:open-usage";

let pending: string | undefined;

export interface UsageFocusDetail {
  appType?: string;
}

export function requestUsageFocus(appType?: string) {
  pending = appType;
  window.dispatchEvent(
    new CustomEvent<UsageFocusDetail>(USAGE_FOCUS_EVENT, {
      detail: { appType },
    }),
  );
}

/** Consume the app filter requested before the dashboard mounted. */
export function takePendingUsageFocus(): string | undefined {
  const value = pending;
  pending = undefined;
  return value;
}
