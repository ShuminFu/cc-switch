/**
 * CCS-727: backend events become desktop notifications, per-event settings
 * apply. Uses a mock notifier instead of tauri-plugin-notification.
 */
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { emitTauriEvent } from "../msw/tauriMocks";
import {
  budgetScopeLabel,
  useDesktopNotifications,
} from "@/hooks/useDesktopNotifications";
import i18n from "i18next";
import { useEnLocale } from "../utils/enLocale";
import { DesktopNotificationSettings } from "@/components/settings/DesktopNotificationSettings";
import type { AppNotification, Notifier } from "@/lib/notifications/service";
import { queryKeys } from "@/lib/query/keys";
import {
  announceUpdateAvailable,
  resetUpdateAnnouncement,
} from "@/lib/notifications/updateAnnouncement";
import type { NotificationSettings } from "@/types";
import type { BudgetAlert } from "@/types/routing";
import { BUDGET_LEDGER_STORAGE_KEY } from "@/lib/notifications/budget";

const api = vi.hoisted(() => ({ getAllProviderHealth: vi.fn() }));
vi.mock("@/lib/api/failover", () => ({
  failoverApi: {
    getAllProviderHealth: (...a: unknown[]) => api.getAllProviderHealth(...a),
  },
}));

const settingsState = vi.hoisted(() => ({
  notifications: undefined as NotificationSettings | undefined,
}));
vi.mock("@/lib/query", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/query")>()),
  useSettingsQuery: () => ({
    data: { notifications: settingsState.notifications },
  }),
}));

const toastMock = vi.hoisted(() => ({ info: vi.fn() }));
vi.mock("sonner", () => ({ toast: toastMock }));

const health = (id: string, healthy: boolean) => ({
  provider_id: id,
  app_type: "claude",
  is_healthy: healthy,
  consecutive_failures: healthy ? 0 : 5,
  last_success_at: null,
  last_failure_at: null,
  last_error: null,
  updated_at: "2026-01-01T00:00:00Z",
});

function Harness({ notifier }: { notifier: Notifier }) {
  useDesktopNotifications(notifier);
  return null;
}

function setup() {
  const notify = vi.fn<(n: AppNotification) => Promise<boolean>>(
    async () => true,
  );
  const client = new QueryClient();
  client.setQueryData(queryKeys.providers.list("claude"), {
    providers: { p1: { id: "p1", name: "Relay One", settingsConfig: {} } },
    currentProviderId: "p1",
  });
  render(
    <QueryClientProvider client={client}>
      <Harness notifier={{ notify }} />
    </QueryClientProvider>,
  );
  return { notify, client };
}

beforeEach(() => {
  settingsState.notifications = undefined;
  api.getAllProviderHealth.mockReset();
  api.getAllProviderHealth.mockResolvedValue([health("p1", true)]);
  toastMock.info.mockReset();
  resetUpdateAnnouncement();
  window.localStorage.removeItem(BUDGET_LEDGER_STORAGE_KEY);
});

const budgetAlert = (
  threshold: 80 | 100,
  percent: number,
  period: "daily" | "monthly" = "daily",
): BudgetAlert => ({
  threshold,
  usage: {
    scope: { kind: "provider", app: "claude", providerId: "p1" },
    period,
    spentUsd: percent / 10,
    limitUsd: 10,
    percent,
  },
});

describe("useDesktopNotifications (CCS-727)", () => {
  it("notifies failover switches with the provider name", async () => {
    const { notify } = setup();
    await act(async () => {
      emitTauriEvent("provider-switched", {
        appType: "claude",
        providerId: "p1",
        source: "manual",
      });
      emitTauriEvent("provider-switched", {
        appType: "claude",
        providerId: "p1",
        source: "failover",
      });
    });
    await waitFor(() => expect(notify).toHaveBeenCalledTimes(1));
    expect(notify.mock.calls[0][0]).toEqual({
      title: "notifications.desktop.failoverSwitchTitle",
      body: "notifications.desktop.failoverSwitchBody",
    });
  });

  it("notifies a breaker that opens after startup, once", async () => {
    const { notify } = setup();
    await waitFor(() => expect(api.getAllProviderHealth).toHaveBeenCalled());
    api.getAllProviderHealth.mockImplementation(async (app: string) =>
      app === "claude" ? [health("p1", false)] : [],
    );
    await act(async () => emitTauriEvent("provider-health-changed", null));
    await waitFor(() => expect(notify).toHaveBeenCalledTimes(1));
    expect(notify.mock.calls[0][0].title).toBe(
      "notifications.desktop.breakerOpenTitle",
    );

    await act(async () => emitTauriEvent("provider-health-changed", null));
    await new Promise((r) => setTimeout(r, 20));
    expect(notify).toHaveBeenCalledTimes(1);
  });

  it("notifies a quota crossing its limit once per crossing", async () => {
    const { notify, client } = setup();
    const key = queryKeys.subscription.quota("claude");
    const quota = (utilization: number) => ({
      success: true,
      tiers: [{ name: "5h", utilization }],
    });
    act(() => {
      client.setQueryData(key, quota(50));
      client.setQueryData(key, quota(93));
      client.setQueryData(key, quota(96));
    });
    await waitFor(() => expect(notify).toHaveBeenCalledTimes(1));
    expect(notify.mock.calls[0][0].title).toBe(
      "notifications.desktop.quotaNearLimitTitle",
    );
    // Dropping below and crossing again notifies again (after the
    // service's duplicate window, which damps flapping).
    const later = Date.now() + 61_000;
    const clock = vi.spyOn(Date, "now").mockReturnValue(later);
    act(() => {
      client.setQueryData(key, quota(10));
      client.setQueryData(key, quota(91));
    });
    await waitFor(() => expect(notify).toHaveBeenCalledTimes(2));
    clock.mockRestore();
  });

  it("notifies sync conflicts and tray switch failures", async () => {
    const { notify } = setup();
    await act(async () => {
      emitTauriEvent("webdav-sync-status-updated", {
        source: "auto",
        status: "error",
        error: "[SYNC_CONFLICT] remote is newer",
      });
      emitTauriEvent("tray-switch-failed", {
        appType: "codex",
        providerId: "x",
        error: "config locked",
      });
    });
    await waitFor(() => expect(notify).toHaveBeenCalledTimes(2));
    expect(notify.mock.calls.map(([n]) => n.title)).toEqual([
      "notifications.desktop.syncConflictTitle",
      "notifications.traySwitchFailed",
    ]);
    expect(notify.mock.calls[1][0].body).toBe("config locked");
  });

  it("notifies an available update once per version", async () => {
    announceUpdateAvailable("9.9.0");
    const { notify } = setup();
    await waitFor(() => expect(notify).toHaveBeenCalledTimes(1));
    act(() => {
      announceUpdateAvailable("9.9.0");
      announceUpdateAvailable("9.9.1");
    });
    await waitFor(() => expect(notify).toHaveBeenCalledTimes(2));
    expect(notify.mock.calls.map(([n]) => n.title)).toEqual([
      "notifications.desktop.updateAvailableTitle",
      "notifications.desktop.updateAvailableTitle",
    ]);
  });

  it("skips events switched off in settings", async () => {
    settingsState.notifications = { failoverSwitch: false };
    const { notify } = setup();
    await act(async () => {
      emitTauriEvent("provider-switched", {
        appType: "claude",
        providerId: "p1",
        source: "failover",
      });
      emitTauriEvent("tray-switch-failed", {
        appType: "claude",
        providerId: "p1",
        error: "e",
      });
    });
    await waitFor(() => expect(notify).toHaveBeenCalledTimes(1));
    expect(notify.mock.calls[0][0].title).toBe(
      "notifications.traySwitchFailed",
    );
  });

  it("notifies each budget crossing once per period, also after a restart", async () => {
    const first = setup();
    await act(async () => {
      emitTauriEvent("budget-alert", budgetAlert(80, 85));
      // The backend repeats a crossing after a proxy restart.
      emitTauriEvent("budget-alert", budgetAlert(80, 86));
    });
    await waitFor(() => expect(first.notify).toHaveBeenCalledTimes(1));
    expect(first.notify.mock.calls[0][0]).toEqual({
      title: "notifications.desktop.budgetWarningTitle",
      body: "routing.budget.alertWarning",
    });

    // 100 % is its own crossing; the monthly budget is its own period.
    await act(async () => {
      emitTauriEvent("budget-alert", budgetAlert(100, 101));
      emitTauriEvent("budget-alert", budgetAlert(80, 80, "monthly"));
    });
    await waitFor(() => expect(first.notify).toHaveBeenCalledTimes(3));
    expect(first.notify.mock.calls[1][0].title).toBe(
      "notifications.desktop.budgetExhaustedTitle",
    );

    // An app restart (new hook, same storage) does not repeat them.
    cleanup();
    const second = setup();
    await act(async () => {
      emitTauriEvent("budget-alert", budgetAlert(100, 102));
      emitTauriEvent("budget-alert", budgetAlert(80, 85));
    });
    await new Promise((r) => setTimeout(r, 20));
    expect(second.notify).not.toHaveBeenCalled();
    // The in-app toast already reports it: no fallback toast here.
    expect(toastMock.info).not.toHaveBeenCalled();
  });

  it("skips budget alerts switched off, without using up the crossing", async () => {
    settingsState.notifications = { budgetAlert: false };
    const { notify } = setup();
    await act(async () => {
      emitTauriEvent("budget-alert", budgetAlert(80, 85));
    });
    await new Promise((r) => setTimeout(r, 20));
    expect(notify).not.toHaveBeenCalled();

    // Switched back on: the next alert of that crossing is delivered.
    settingsState.notifications = { budgetAlert: true };
    cleanup();
    const again = setup();
    await act(async () => {
      emitTauriEvent("budget-alert", budgetAlert(80, 86));
    });
    await waitFor(() => expect(again.notify).toHaveBeenCalledTimes(1));
  });

  // CCS-1307: the backend's low-balance alert, with its own toggle.
  it("notifies a low balance unless switched off", async () => {
    const alert = {
      app: "claude",
      providerId: "p1",
      providerName: "Relay",
      remaining: 1.5,
      unit: "USD",
      threshold: 5,
      action: "block",
    };
    const { notify } = setup();
    await act(async () => {
      emitTauriEvent("low-balance", alert);
    });
    await waitFor(() => expect(notify).toHaveBeenCalledTimes(1));
    expect(notify.mock.calls[0][0]).toEqual({
      title: "notifications.lowBalance.title",
      body: "notifications.lowBalance.body notifications.lowBalance.blocked",
    });
    expect(toastMock.info).not.toHaveBeenCalled();

    cleanup();
    settingsState.notifications = { lowBalance: false };
    const off = setup();
    await act(async () => {
      emitTauriEvent("low-balance", { ...alert, providerId: "p2" });
    });
    await new Promise((r) => setTimeout(r, 20));
    expect(off.notify).not.toHaveBeenCalled();
  });

  it("falls back to an in-app toast when the desktop notifier fails", async () => {
    const notify = vi.fn(async () => false);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Harness notifier={{ notify }} />
      </QueryClientProvider>,
    );
    await act(async () => {
      emitTauriEvent("provider-switched", {
        appType: "claude",
        providerId: "p9",
        source: "failover",
      });
    });
    await waitFor(() =>
      expect(toastMock.info).toHaveBeenCalledWith(
        "notifications.desktop.failoverSwitchTitle",
        expect.objectContaining({
          description: "notifications.desktop.failoverSwitchBody",
        }),
      ),
    );
  });
});

describe("DesktopNotificationSettings (CCS-727)", () => {
  function SettingsHarness({
    initial,
    onChange,
  }: {
    initial?: NotificationSettings;
    onChange: (value: NotificationSettings) => void;
  }) {
    const [value, setValue] = useState(initial);
    return (
      <DesktopNotificationSettings
        value={value}
        onChange={(next) => {
          setValue(next);
          onChange(next);
        }}
      />
    );
  }

  it("shows one switch per event, on unless switched off", () => {
    const onChange = vi.fn();
    render(
      <SettingsHarness initial={{ breakerOpen: false }} onChange={onChange} />,
    );
    const switches = screen.getAllByRole("switch");
    expect(switches).toHaveLength(8);
    // CCS-1307: the low-balance alert has its own toggle.
    expect(
      screen.getByRole("switch", {
        name: "settings.desktopNotifications.lowBalance",
      }),
    ).toBeChecked();
    expect(
      screen.getByRole("switch", {
        name: "settings.desktopNotifications.budgetAlert",
      }),
    ).toBeChecked();
    expect(
      screen.getByRole("switch", {
        name: "settings.desktopNotifications.breakerOpen",
      }),
    ).not.toBeChecked();
    const quota = screen.getByRole("switch", {
      name: "settings.desktopNotifications.quotaNearLimit",
    });
    expect(quota).toBeChecked();

    fireEvent.click(quota);
    expect(onChange).toHaveBeenLastCalledWith({
      breakerOpen: false,
      quotaNearLimit: false,
    });
  });
});

describe("budget scope label (CCS-1039)", () => {
  useEnLocale([
    "routing.budget.global",
    "routing.budget.alertWarning",
    "routing.budget.period.daily",
  ]);

  it("names apps by their full product name", () => {
    const t = i18n.t.bind(i18n);
    const client = new QueryClient();
    expect(budgetScopeLabel({ kind: "app", app: "claude" }, t, client)).toBe(
      "Claude Code",
    );
    expect(budgetScopeLabel({ kind: "app", app: "codex" }, t, client)).toBe(
      "Codex",
    );
    expect(
      budgetScopeLabel({ kind: "app", app: "unknown-app" }, t, client),
    ).toBe("unknown-app");
    expect(budgetScopeLabel({ kind: "global" } as never, t, client)).toBe(
      "All apps",
    );
  });

  it("names a provider scope by the provider's name", () => {
    const t = i18n.t.bind(i18n);
    const client = new QueryClient();
    client.setQueryData(queryKeys.providers.list("claude"), {
      providers: { p1: { id: "p1", name: "Relay One", settingsConfig: {} } },
      currentProviderId: "p1",
    });
    expect(
      budgetScopeLabel(
        { kind: "provider", app: "claude", providerId: "p1" },
        t,
        client,
      ),
    ).toBe("Relay One");
  });

  it("puts the product name in the desktop notification", async () => {
    const { notify } = setup();
    await act(async () => {
      emitTauriEvent("budget-alert", {
        threshold: 80,
        usage: {
          scope: { kind: "app", app: "claude" },
          period: "daily",
          spentUsd: 8,
          limitUsd: 10,
          percent: 80,
        },
      });
    });
    await waitFor(() => expect(notify).toHaveBeenCalledTimes(1));
    expect(notify.mock.calls[0][0].body).toBe(
      "Claude Code has used 80 % of its Today budget ($8.00 of $10.00)",
    );
  });
});
