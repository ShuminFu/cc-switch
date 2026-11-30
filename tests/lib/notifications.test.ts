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
import type { NotificationSettings } from "@/types";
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
    [{ status: "error", error: "[SYNC_CONFLICT] remote changed" }, true],
    [{ status: "error", errorSource: "conflict", error: "x" }, true],
    [{ status: "error", error: "network" }, false],
    [{ status: "success" }, false],
    [null, false],
  ])("sync conflict status %j -> %s", (payload, expected) => {
    expect(isSyncConflictStatus(payload)).toBe(expected);
  });
});
