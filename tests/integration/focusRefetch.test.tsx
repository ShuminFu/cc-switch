/**
 * REF-03 acceptance: "focusing the window triggers no more than 5 IPC calls".
 *
 * Mounts the real App (main provider view) and the usage dashboard with the
 * app's own QueryClient defaults, simulates the window being hidden and shown
 * again, and counts the Tauri commands that reach the MSW IPC mock. Every
 * `invoke` in tests goes through `tests/msw/tauriMocks.ts` as one POST, so a
 * request count here is an IPC call count in the app.
 */
import { Suspense, type ReactNode } from "react";
import {
  QueryClient,
  QueryClientProvider,
  focusManager,
} from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { queryClient as appQueryClient } from "@/lib/query/queryClient";
import { UpdateProvider } from "@/contexts/UpdateContext";
import { ThemeProvider } from "@/components/theme-provider";
import { server } from "../msw/server";
import { setSettings } from "../msw/state";
import { emitTauriEvent } from "../msw/tauriMocks";

const TAURI = "http://tauri.local";
const ok = (payload: unknown) => () => HttpResponse.json(payload as never);

/** Commands the shared MSW handlers don't cover but these views call. */
const viewHandlers = [
  http.post(
    `${TAURI}/list_profiles`,
    ok({
      profiles: [],
      currentIds: {
        claude: null,
        claudeDesktop: null,
        codex: null,
        gemini: null,
        grokbuild: null,
        opencode: null,
        openclaw: null,
        hermes: null,
      },
    }),
  ),
  http.post(`${TAURI}/get_profile_status`, ok(null)),
  http.post(`${TAURI}/check_live_external_edits`, ok([])),
  http.post(`${TAURI}/get_auto_failover_enabled`, ok(false)),
  http.post(
    `${TAURI}/get_preset_feed_status`,
    ok({
      enabled: false,
      url: "",
      defaultUrl: "",
      version: null,
      lastUpdatedAt: null,
      lastCheckedAt: null,
      lastError: null,
    }),
  ),
  http.post(`${TAURI}/take_last_crash`, ok(null)),
  http.post(`${TAURI}/set_window_theme`, ok(null)),
  http.post(`${TAURI}/check_for_update`, ok(null)),
  http.post(`${TAURI}/get_installed_skills`, ok([])),
  // usage dashboard
  http.post(`${TAURI}/get_fx_config`, ok({ displayCurrency: "USD" })),
  http.post(
    `${TAURI}/get_rollup_timezone_info`,
    ok({
      currentOffsetMinutes: 0,
      rollupOffsetsMinutes: [],
      mismatched: false,
    }),
  ),
  http.post(`${TAURI}/get_usage_summary_by_app`, ok([])),
  http.post(`${TAURI}/get_usage_trends`, ok([])),
  http.post(`${TAURI}/get_quota_windows`, ok([])),
  http.post(
    `${TAURI}/get_cross_device_usage`,
    ok({ sharingEnabled: false, devices: [], daily: [] }),
  ),
  http.post(
    `${TAURI}/get_request_logs`,
    ok({ data: [], total: 0, page: 0, pageSize: 20 }),
  ),
  http.post(`${TAURI}/get_provider_stats`, ok([])),
  http.post(`${TAURI}/get_model_stats`, ok([])),
  http.post(
    `${TAURI}/get_month_forecast`,
    ok({
      month: "2026-12",
      monthToDateUsd: "0",
      forecastUsd: "0",
      dailyRunRateUsd: "0",
      daysInMonth: 31,
      basisDays: 0,
      weekdayAdjusted: false,
    }),
  ),
];

/** Records every IPC command and any command no handler answered. */
function recordInvokes() {
  const calls: string[] = [];
  const unhandled: string[] = [];
  const command = (request: Request) => {
    const url = new URL(request.url);
    return url.host === "tauri.local" ? url.pathname.slice(1) : null;
  };
  const onStart = ({ request }: { request: Request }) => {
    const name = command(request);
    if (name) calls.push(name);
  };
  const onUnhandled = ({ request }: { request: Request }) => {
    const name = command(request);
    if (name) unhandled.push(name);
  };
  server.events.on("request:start", onStart);
  server.events.on("request:unhandled", onUnhandled);
  return {
    calls,
    unhandled,
    take() {
      return calls.splice(0).sort();
    },
    stop() {
      server.events.removeListener("request:start", onStart);
      server.events.removeListener("request:unhandled", onUnhandled);
    },
  };
}

function setVisibility(state: "hidden" | "visible") {
  Object.defineProperty(document, "visibilityState", {
    configurable: true,
    get: () => state,
  });
  window.dispatchEvent(new Event("visibilitychange"));
}

/** Hide the window, let `awayMs` pass, show it again and wait for fetches. */
async function leaveAndReturn(client: QueryClient, awayMs: number) {
  await act(async () => {
    setVisibility("hidden");
    vi.setSystemTime(Date.now() + awayMs);
    setVisibility("visible");
  });
  await settle(client);
}

async function settle(client: QueryClient) {
  // Let queued fetches start, then wait until none is in flight.
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 50));
  });
  await waitFor(() => expect(client.isFetching()).toBe(0), { timeout: 5000 });
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 50));
  });
}

function renderWithAppDefaults(ui: ReactNode) {
  // The app's real defaults (staleTime, refetchOnWindowFocus, retry) on a
  // fresh cache so tests don't share data.
  const client = new QueryClient({
    defaultOptions: appQueryClient.getDefaultOptions(),
  });
  render(
    <QueryClientProvider client={client}>
      <ThemeProvider defaultTheme="system" storageKey="cc-switch-theme">
        <UpdateProvider>
          <Suspense fallback={<div data-testid="loading">loading</div>}>
            {ui}
          </Suspense>
        </UpdateProvider>
      </ThemeProvider>
    </QueryClientProvider>,
  );
  return client;
}

/** REF-03 acceptance criterion. */
const FOCUS_BUDGET = 5;

/**
 * What the provider view re-reads on every focus, by design:
 * - providers + current provider (`staleTime: 0`): the tray and
 *   `cc-switch-cli` can switch providers outside the UI;
 * - live-config external edits (`refetchOnWindowFocus: "always"`): detecting
 *   edits made in other tools while the window was away is its purpose;
 * - profile drift status (5 s stale time): same, for profile slots.
 */
const PROVIDER_VIEW_ON_FOCUS = [
  "check_live_external_edits",
  "get_current_provider",
  "get_profile_status",
  "get_providers",
];

describe("window focus refetch budget (REF-03)", () => {
  let invokes: ReturnType<typeof recordInvokes>;

  beforeEach(() => {
    // Only Date is faked: react-query's staleness uses Date.now(), while its
    // own timers and MSW keep running on real time.
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.stubGlobal(
      "matchMedia",
      (query: string) =>
        ({
          matches: false,
          media: query,
          onchange: null,
          addEventListener: () => {},
          removeEventListener: () => {},
          addListener: () => {},
          removeListener: () => {},
          dispatchEvent: () => false,
        }) as MediaQueryList,
    );
    localStorage.clear();
    // Past the first-run notice, as for any returning user.
    setSettings({ firstRunNoticeConfirmed: true });
    server.use(...viewHandlers);
    invokes = recordInvokes();
  });

  afterEach(() => {
    invokes.stop();
    setVisibility("visible");
    focusManager.setFocused(undefined);
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  async function mountProviderView() {
    const { default: App } = await import("@/App");
    const client = renderWithAppDefaults(<App />);
    await screen.findByText("Claude Default", undefined, { timeout: 5000 });
    await settle(client);
    invokes.take();
    return client;
  }

  async function mountUsageDashboard() {
    localStorage.setItem("cc-switch-last-view", "settings");
    const { default: App } = await import("@/App");
    const client = renderWithAppDefaults(<App />);
    const usageTab = await screen.findByRole(
      "tab",
      { name: "usage.title" },
      { timeout: 5000 },
    );
    act(() => {
      fireEvent.mouseDown(usageTab);
    });
    await waitFor(() =>
      expect(invokes.calls).toContain("get_usage_summary_by_app"),
    );
    await settle(client);
    invokes.take();
    return client;
  }

  it("main provider view: a focus re-reads only always-fresh data", async () => {
    const client = await mountProviderView();

    // Back within the 30 s default stale time.
    await leaveAndReturn(client, 5_000);
    expect(invokes.take()).toEqual(PROVIDER_VIEW_ON_FOCUS);

    // Back after ten minutes: everything past 30 s is stale, but settings,
    // proxy / takeover status, failover queue, auto-failover and the profile
    // list are kept fresh by mutations and event bridges instead.
    await leaveAndReturn(client, 10 * 60_000);
    const afterLongAway = invokes.take();
    expect(afterLongAway).toEqual(PROVIDER_VIEW_ON_FOCUS);
    expect(afterLongAway.length).toBeLessThanOrEqual(FOCUS_BUDGET);

    // Flicking straight back: profile drift was read under 5 s ago.
    await leaveAndReturn(client, 0);
    expect(invokes.take()).toEqual(
      PROVIDER_VIEW_ON_FOCUS.filter((c) => c !== "get_profile_status"),
    );

    expect(invokes.unhandled).toEqual([]);
  }, 20_000);

  it("main provider view: tray proxy changes still refresh the skipped queries", async () => {
    const client = await mountProviderView();

    // Tray "Auto" mode / provider click (tray.rs) emits proxy-flags-changed.
    await act(async () => {
      emitTauriEvent("proxy-flags-changed", {
        appType: "claude",
        proxyEnabled: true,
        autoFailoverEnabled: true,
      });
    });
    await settle(client);
    expect(invokes.take()).toEqual([
      "get_auto_failover_enabled",
      "get_proxy_status",
      "get_proxy_takeover_status",
    ]);
  }, 20_000);

  it("usage dashboard: a focus re-reads at most the budget", async () => {
    const client = await mountUsageDashboard();

    await leaveAndReturn(client, 5_000);
    expect(invokes.take()).toEqual(["get_current_provider", "get_providers"]);

    // Ten usage queries are past their stale time here; only cross-device
    // totals (written by cloud sync, no event) are re-read.
    await leaveAndReturn(client, 10 * 60_000);
    const afterLongAway = invokes.take();
    expect(afterLongAway).toEqual([
      "get_cross_device_usage",
      "get_current_provider",
      "get_providers",
    ]);
    expect(afterLongAway.length).toBeLessThanOrEqual(FOCUS_BUDGET);
    expect(invokes.unhandled).toEqual([]);
  }, 20_000);

  it("usage dashboard: new usage rows refresh it even while hidden", async () => {
    const client = await mountUsageDashboard();

    await act(async () => {
      setVisibility("hidden");
      emitTauriEvent("usage-log-recorded", null);
    });
    await settle(client);
    const refreshed = invokes.take();
    for (const command of [
      "get_usage_summary_by_app",
      "get_usage_trends",
      "get_provider_stats",
      "get_model_stats",
      "get_request_logs",
      "get_month_forecast",
      "get_quota_windows",
    ]) {
      expect(refreshed).toContain(command);
    }

    // So coming back right after does not read them again.
    await act(async () => {
      setVisibility("visible");
    });
    await settle(client);
    expect(invokes.take()).toEqual(["get_current_provider", "get_providers"]);
  }, 20_000);
});
