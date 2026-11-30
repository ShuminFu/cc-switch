import type { BudgetAlert, BudgetPeriod, BudgetScope } from "@/types/routing";

/**
 * Budget alerts as desktop notifications (CCS-701 → CCS-727).
 *
 * The backend emits one `budget-alert` per scope, period and threshold
 * (80 % / 100 %), but its record of what it already alerted lives in the
 * proxy's spend counters: a proxy or app restart forgets it and the next
 * priced request alerts the same crossing again. The ledger remembers what
 * was notified per calendar period (persisted in localStorage when
 * available), so each crossing reaches the desktop once per day / month.
 */

const pad = (n: number) => String(n).padStart(2, "0");

/** Local calendar period an alert belongs to: `YYYY-MM-DD` or `YYYY-MM`. */
export function budgetPeriodId(period: BudgetPeriod, now: Date): string {
  const month = `${now.getFullYear()}-${pad(now.getMonth() + 1)}`;
  return period === "daily" ? `${month}-${pad(now.getDate())}` : month;
}

function scopeKey(scope: BudgetScope): string {
  switch (scope.kind) {
    case "provider":
      return `provider:${scope.app}:${scope.providerId}`;
    case "app":
      return `app:${scope.app}`;
    default:
      return "global";
  }
}

/** One crossing: scope, period, threshold and the calendar period. */
export function budgetAlertKey(alert: BudgetAlert, now: Date): string {
  const { usage, threshold } = alert;
  return [
    scopeKey(usage.scope),
    usage.period,
    threshold,
    budgetPeriodId(usage.period, now),
  ].join("|");
}

export const BUDGET_LEDGER_STORAGE_KEY = "cc-switch:budget-alerts-notified";

type LedgerStorage = Pick<Storage, "getItem" | "setItem">;

function defaultStorage(): LedgerStorage | null {
  try {
    return typeof window !== "undefined" ? window.localStorage : null;
  } catch {
    return null;
  }
}

/** Crossings already notified in the current day / month. */
export class BudgetAlertLedger {
  private readonly seen = new Set<string>();

  constructor(
    private readonly storage: LedgerStorage | null = defaultStorage(),
  ) {
    try {
      const raw = this.storage?.getItem(BUDGET_LEDGER_STORAGE_KEY);
      const parsed: unknown = raw ? JSON.parse(raw) : [];
      if (Array.isArray(parsed)) {
        for (const key of parsed) {
          if (typeof key === "string") this.seen.add(key);
        }
      }
    } catch {
      // Unreadable storage: start empty (at worst one repeat).
    }
  }

  /**
   * True the first time `alert` is seen in its period (and records it);
   * false for a repeat of an already notified crossing.
   */
  claim(alert: BudgetAlert, now: Date = new Date()): boolean {
    const key = budgetAlertKey(alert, now);
    if (this.seen.has(key)) return false;
    // Keys of past days / months can never match again.
    const current = new Set([
      budgetPeriodId("daily", now),
      budgetPeriodId("monthly", now),
    ]);
    for (const old of this.seen) {
      if (!current.has(old.slice(old.lastIndexOf("|") + 1))) {
        this.seen.delete(old);
      }
    }
    this.seen.add(key);
    try {
      this.storage?.setItem(
        BUDGET_LEDGER_STORAGE_KEY,
        JSON.stringify([...this.seen]),
      );
    } catch {
      // Not persisted: still deduplicated for this session.
    }
    return true;
  }
}
