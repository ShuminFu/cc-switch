/** CCS-727: notification service and event detectors, with a mock notifier. */
import { describe, expect, it, vi } from "vitest";
import {
  DUPLICATE_WINDOW_MS,
  NotificationService,
  isNotificationEnabled,
  type AppNotification,
  type Notifier,
} from "@/lib/notifications/service";
import {
  healthSnapshot,
  isSyncConflictStatus,
  nearLimitTier,
  newlyOpenedBreakers,
} from "@/lib/notifications/detectors";
import {
  BudgetAlertLedger,
  budgetAlertKey,
  budgetPeriodId,
} from "@/lib/notifications/budget";
import type { NotificationSettings } from "@/types";
import type { BudgetAlert } from "@/types/routing";
import type { ProviderHealth } from "@/types/proxy";

function mockNotifier(delivers = true) {
  const notify = vi.fn<(n: AppNotification) => Promise<boolean>>(
    async () => delivers,
  );
  return { notify } satisfies Notifier;
}

function setup(
  settings: NotificationSettings | undefined = undefined,
  delivers = true,
) {
  let now = 1_000;
  const notifier = mockNotifier(delivers);
  const fallback = mockNotifier(true);
  const service = new NotificationService({
    notifier,
    fallback,
    getSettings: () => settings,
    now: () => now,
  });
  return {
    service,
    notifier,
    fallback,
    advance: (ms: number) => {
      now += ms;
    },
  };
}

describe("NotificationService (CCS-727)", () => {
  it("delivers enabled events through the notifier", async () => {
    const { service, notifier, fallback } = setup();
    await expect(
      service.notify("failoverSwitch", { title: "T", body: "B" }),
    ).resolves.toBe(true);
    expect(notifier.notify).toHaveBeenCalledWith({ title: "T", body: "B" });
    expect(fallback.notify).not.toHaveBeenCalled();
  });

  it("respects the per-event settings (absent = on)", async () => {
    const { service, notifier } = setup({
      breakerOpen: false,
      quotaNearLimit: true,
    });
    await service.notify("breakerOpen", { title: "off" });
    await service.notify("quotaNearLimit", { title: "on" });
    await service.notify("syncConflict", { title: "default" });
    expect(notifier.notify.mock.calls.map(([n]) => n.title)).toEqual([
      "on",
      "default",
    ]);
    expect(isNotificationEnabled(undefined, "updateAvailable")).toBe(true);
  });

  it("suppresses duplicates within the window", async () => {
    const { service, notifier, advance } = setup();
    await service.notify("breakerOpen", { title: "A" }, { key: "claude:p1" });
    await service.notify("breakerOpen", { title: "A'" }, { key: "claude:p1" });
    await service.notify("breakerOpen", { title: "B" }, { key: "claude:p2" });
    advance(DUPLICATE_WINDOW_MS);
    await service.notify("breakerOpen", { title: "A" }, { key: "claude:p1" });
    expect(notifier.notify.mock.calls.map(([n]) => n.title)).toEqual([
      "A",
      "B",
      "A",
    ]);
  });

  it("falls back to the in-app notifier when the desktop one fails", async () => {
    const { service, fallback } = setup(undefined, false);
    await expect(service.notify("switchFailed", { title: "x" })).resolves.toBe(
      true,
    );
    expect(fallback.notify).toHaveBeenCalledWith({ title: "x" });
  });

  it("treats a throwing notifier as not delivered", async () => {
    const fallback = mockNotifier();
    const service = new NotificationService({
      notifier: { notify: () => Promise.reject(new Error("no plugin")) },
      fallback,
      getSettings: () => undefined,
    });
    await service.notify("updateAvailable", { title: "u" });
    expect(fallback.notify).toHaveBeenCalled();
  });

  it("can skip the fallback for events already shown in-app", async () => {
    const { service, fallback } = setup(undefined, false);
    await expect(
      service.notify("syncConflict", { title: "x" }, { fallback: false }),
    ).resolves.toBe(false);
    expect(fallback.notify).not.toHaveBeenCalled();
  });
});

const health = (id: string, healthy: boolean): ProviderHealth => ({
  provider_id: id,
  app_type: "claude",
  is_healthy: healthy,
  consecutive_failures: healthy ? 0 : 5,
  last_success_at: null,
  last_failure_at: null,
  last_error: null,
  updated_at: "2026-01-01T00:00:00Z",
});

describe("notification detectors (CCS-727)", () => {
  it.each([
    [{ success: true, tiers: [{ name: "5h", utilization: 95.4 }] }, "5h", 95],
    [
      {
        success: true,
        tiers: [
          { name: "5h", utilization: 40 },
          { name: "week", utilization: 91 },
        ],
      },
      "week",
      91,
    ],
    [{ success: true, data: [{ planName: "p", used: 9, total: 10 }] }, "p", 90],
    [{ success: true, data: [{ remaining: 0.5, total: 10 }] }, "", 95],
  ])("near limit: %j", (result, name, percent) => {
    expect(nearLimitTier(result)).toEqual({ name, percent });
  });

  it.each([
    [{ success: true, tiers: [{ name: "5h", utilization: 89 }] }],
    [{ success: false, tiers: [{ name: "5h", utilization: 99 }] }],
    [{ success: true, data: [{ used: 5, total: 0 }] }],
    [null],
    ["text"],
  ])("not near limit: %j", (result) => {
    expect(nearLimitTier(result)).toBeNull();
  });

  it("reports breakers that opened since the last snapshot", () => {
    expect(newlyOpenedBreakers(undefined, [health("a", false)])).toEqual([]);
    const before = healthSnapshot([health("a", true), health("b", false)]);
    const now = [health("a", false), health("b", false), health("c", false)];
    expect(newlyOpenedBreakers(before, now).map((h) => h.provider_id)).toEqual([
      "a",
      "c",
    ]);
  });

  it.each([
    [
      {
        source: "auto",
        status: "error",
        error: "[SYNC_CONFLICT] remote changed",
      },
      true,
    ],
    [{ source: "auto", status: "error", error: "network" }, false],
    [{ source: "auto", status: "success" }, false],
  ])("sync conflict status %j -> %s", (payload, expected) => {
    expect(isSyncConflictStatus(payload)).toBe(expected);
  });
});

describe("BudgetAlertLedger (CCS-701 → CCS-727)", () => {
  const alert = (
    threshold: 80 | 100,
    period: "daily" | "monthly",
    providerId = "p1",
  ): BudgetAlert => ({
    threshold,
    usage: {
      scope: { kind: "provider", app: "claude", providerId },
      period,
      spentUsd: 9,
      limitUsd: 10,
      percent: threshold,
    },
  });

  function memoryStorage() {
    const data = new Map<string, string>();
    return {
      getItem: (k: string) => data.get(k) ?? null,
      setItem: (k: string, v: string) => void data.set(k, v),
      data,
    };
  }

  const day1 = new Date(2026, 10, 29, 23, 0);
  const day2 = new Date(2026, 10, 30, 9, 0);
  const nextMonth = new Date(2026, 11, 1, 9, 0);

  it("keys a crossing by scope, period, threshold and calendar period", () => {
    expect(budgetPeriodId("daily", day1)).toBe("2026-11-29");
    expect(budgetPeriodId("monthly", day1)).toBe("2026-11");
    expect(budgetAlertKey(alert(80, "daily"), day1)).toBe(
      "provider:claude:p1|daily|80|2026-11-29",
    );
    expect(
      budgetAlertKey(
        {
          threshold: 100,
          usage: { ...alert(100, "monthly").usage, scope: { kind: "global" } },
        },
        day1,
      ),
    ).toBe("global|monthly|100|2026-11");
  });

  it("claims each crossing once per period", () => {
    const ledger = new BudgetAlertLedger(memoryStorage());
    expect(ledger.claim(alert(80, "daily"), day1)).toBe(true);
    expect(ledger.claim(alert(80, "daily"), day1)).toBe(false);
    expect(ledger.claim(alert(100, "daily"), day1)).toBe(true);
    expect(ledger.claim(alert(80, "monthly"), day1)).toBe(true);
    expect(ledger.claim(alert(80, "daily", "p2"), day1)).toBe(true);
    // A new day: the daily crossing can notify again, the monthly cannot.
    expect(ledger.claim(alert(80, "daily"), day2)).toBe(true);
    expect(ledger.claim(alert(80, "monthly"), day2)).toBe(false);
    // A new month: both again.
    expect(ledger.claim(alert(80, "monthly"), nextMonth)).toBe(true);
  });

  it("survives a restart through storage and prunes past periods", () => {
    const storage = memoryStorage();
    new BudgetAlertLedger(storage).claim(alert(80, "daily"), day1);
    new BudgetAlertLedger(storage).claim(alert(80, "monthly"), day1);
    const restarted = new BudgetAlertLedger(storage);
    expect(restarted.claim(alert(80, "daily"), day1)).toBe(false);
    expect(restarted.claim(alert(80, "monthly"), day1)).toBe(false);

    restarted.claim(alert(100, "daily"), day2);
    const stored = JSON.parse(
      storage.data.get("cc-switch:budget-alerts-notified")!,
    ) as string[];
    expect(stored).not.toContain("provider:claude:p1|daily|80|2026-11-29");
    expect(stored).toContain("provider:claude:p1|monthly|80|2026-11");
  });

  it("still deduplicates when storage is unavailable or broken", () => {
    const broken = {
      getItem: () => "{not json",
      setItem: () => {
        throw new Error("quota");
      },
    };
    const ledger = new BudgetAlertLedger(broken);
    expect(ledger.claim(alert(80, "daily"), day1)).toBe(true);
    expect(ledger.claim(alert(80, "daily"), day1)).toBe(false);
    expect(new BudgetAlertLedger(null).claim(alert(80, "daily"), day1)).toBe(
      true,
    );
  });

  it("budgetAlert is a notification event that can be switched off", () => {
    expect(isNotificationEnabled(undefined, "budgetAlert")).toBe(true);
    expect(isNotificationEnabled({ budgetAlert: false }, "budgetAlert")).toBe(
      false,
    );
  });
});
