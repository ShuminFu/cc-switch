import { act, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "i18next";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { emitTauriEvent, tauriListenerCount } from "../msw/tauriMocks";
import { useEnLocale } from "../utils/enLocale";
import { createTestQueryClient } from "../utils/testQueryClient";
import healthDashboardEn from "@/i18n/features/healthDashboard/en.json";
import type { AppId } from "@/lib/api/types";
import type {
  ProviderHealthDashboard as Dashboard,
  ProviderHealthRow,
} from "@/lib/api/health";

const api = vi.hoisted(() => ({
  getDashboard: vi.fn(),
  getAllProviderHealth: vi.fn(),
  getProviderHealth: vi.fn(),
  getCircuitBreakerStats: vi.fn(),
  resetCircuitBreaker: vi.fn(),
  testApiEndpoints: vi.fn(),
}));

vi.mock("@/lib/api/health", () => ({
  healthApi: { getDashboard: () => api.getDashboard() },
}));
vi.mock("@/lib/api/failover", () => ({
  failoverApi: {
    getAllProviderHealth: (...a: unknown[]) => api.getAllProviderHealth(...a),
    getProviderHealth: (...a: unknown[]) => api.getProviderHealth(...a),
    getCircuitBreakerStats: (...a: unknown[]) =>
      api.getCircuitBreakerStats(...a),
    resetCircuitBreaker: (...a: unknown[]) => api.resetCircuitBreaker(...a),
  },
}));
vi.mock("@/lib/api/vscode", () => ({
  vscodeApi: {
    testApiEndpoints: (...a: unknown[]) => api.testApiEndpoints(...a),
  },
}));
vi.mock("@/lib/query/queries", () => ({
  useSettingsQuery: () => ({ data: undefined }),
}));

import { ProviderHealthDashboard } from "@/components/health/ProviderHealthDashboard";
import { useProxyEvents } from "@/hooks/useProxyEvents";

const APPS: AppId[] = ["claude", "codex", "gemini"];
const PER_APP = 10;

function row(
  appType: AppId,
  i: number,
  over: Partial<ProviderHealthRow> = {},
): ProviderHealthRow {
  return {
    appType,
    providerId: `p${i}`,
    providerName: `Provider ${i}`,
    isCurrent: i === 0,
    baseUrl: `https://${appType}-${i}.example`,
    state: "closed",
    openReason: null,
    nextRetryInSecs: null,
    isHealthy: true,
    consecutiveFailures: 0,
    lastError: null,
    lastFailureAt: null,
    cooldown: null,
    quotaDemotion: null,
    budget: null,
    stats: {
      requests: 10,
      errors: 1,
      errorRate: 0.1,
      p50LatencyMs: 420,
      p95LatencyMs: 1800,
      ttftP50Ms: 250,
      ttftP95Ms: 600,
      sparkline: Array.from({ length: 24 }, () => ({
        requests: 1,
        errors: 0,
        p50LatencyMs: 400,
      })),
    },
    ...over,
  };
}

function dashboard(
  patch?: (r: ProviderHealthRow) => ProviderHealthRow,
): Dashboard {
  const rows = APPS.flatMap((app) =>
    Array.from({ length: PER_APP }, (_, i) => row(app, i)),
  );
  return {
    proxyRunning: true,
    generatedAt: 0,
    windowSecs: 86400,
    rows: patch ? rows.map(patch) : rows,
    sharedBudgets: [],
  };
}

function Shell() {
  // App mounts this once; the dashboard must not add its own subscriptions.
  useProxyEvents();
  return <ProviderHealthDashboard />;
}

async function flush() {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(0);
  });
}

describe("provider health dashboard (CCS-728)", () => {
  let client: QueryClient;

  beforeEach(() => {
    vi.useFakeTimers();
    Object.values(api).forEach((fn) => fn.mockReset());
    client = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: 10_000 } },
    });
  });

  afterEach(() => {
    client.clear();
    vi.useRealTimers();
  });

  it("feeds the whole table from one IPC call and one event subscription", async () => {
    api.getDashboard.mockResolvedValue(dashboard());
    render(
      <QueryClientProvider client={client}>
        <Shell />
      </QueryClientProvider>,
    );
    await flush();

    expect(screen.getAllByTestId(/^health-row-/)).toHaveLength(
      APPS.length * PER_APP,
    );
    expect(api.getDashboard).toHaveBeenCalledTimes(1);
    // No per-row health / breaker requests.
    expect(api.getAllProviderHealth).not.toHaveBeenCalled();
    expect(api.getProviderHealth).not.toHaveBeenCalled();
    expect(api.getCircuitBreakerStats).not.toHaveBeenCalled();
    // One subscription per event for the whole table (the app-wide one).
    expect(tauriListenerCount("provider-health-changed")).toBe(1);
    expect(tauriListenerCount("proxy-state-changed")).toBe(1);

    // No polling.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5 * 60_000);
    });
    expect(api.getDashboard).toHaveBeenCalledTimes(1);

    // A health event refreshes the table with one call and shows the reason.
    api.getDashboard.mockResolvedValue(
      dashboard((r) =>
        r.appType === "codex" && r.providerId === "p3"
          ? {
              ...r,
              state: "open",
              openReason: "rate_limited",
              nextRetryInSecs: 30,
            }
          : r,
      ),
    );
    await act(async () => {
      emitTauriEvent("provider-health-changed", null);
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(500);
    });
    expect(api.getDashboard).toHaveBeenCalledTimes(2);
    expect(screen.getByTestId("health-reason-codex:p3")).toHaveTextContent(
      "proxy.circuitState.reason.rate_limited",
    );

    // proxy-state-changed also refreshes it.
    await act(async () => {
      emitTauriEvent("proxy-state-changed", null);
    });
    await flush();
    expect(api.getDashboard).toHaveBeenCalledTimes(3);
  });

  it("speed-tests every endpoint of the table in one batched call", async () => {
    api.getDashboard.mockResolvedValue(dashboard());
    api.testApiEndpoints.mockImplementation(async (urls: string[]) =>
      urls.map((url) => ({ url, latency: 123, status: 200 })),
    );
    render(
      <QueryClientProvider client={client}>
        <Shell />
      </QueryClientProvider>,
    );
    await flush();

    await act(async () => {
      fireEvent.click(screen.getByText("healthDashboard.testAll"));
    });
    await flush();

    expect(api.testApiEndpoints).toHaveBeenCalledTimes(1);
    expect(api.testApiEndpoints.mock.calls[0][0]).toHaveLength(
      APPS.length * PER_APP,
    );
    expect(screen.getByTestId("health-row-claude:p1")).toHaveTextContent(
      "123 ms",
    );
  });
});

describe("provider health dashboard: routing state (CCS-704/714/701)", () => {
  useEnLocale([
    "routing.budget.period.daily",
    "routing.budget.period.monthly",
    "routing.budget.action.block",
    "routing.budget.global",
  ]);
  beforeAll(() => {
    // The dashboard's own copy lives in its feature locale.
    const { cooldown, quotaDemoted, overBudget, sharedBudgets, colBudget } =
      healthDashboardEn.healthDashboard;
    i18n.addResourceBundle(
      i18n.language,
      "translation",
      {
        healthDashboard: {
          cooldown,
          quotaDemoted,
          overBudget,
          sharedBudgets,
          colBudget,
        },
      },
      true,
      true,
    );
  });

  const NOW = new Date(2026, 10, 30, 12, 0, 0).getTime();
  let client: QueryClient;

  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(NOW);
    Object.values(api).forEach((fn) => fn.mockReset());
    client = createTestQueryClient();
  });

  afterEach(() => {
    client.clear();
    vi.useRealTimers();
  });

  function withRouting(): Dashboard {
    const base = dashboard((r) => {
      if (r.appType !== "claude") return r;
      if (r.providerId === "p1") {
        return {
          ...r,
          cooldown: {
            providerId: "p1",
            kind: "rate_limited",
            remainingSecs: 90,
            untilEpochMs: NOW + 90_000,
            source: "retry-after: 90",
          },
        };
      }
      if (r.providerId === "p2") {
        return {
          ...r,
          quotaDemotion: {
            providerId: "p2",
            kind: "quota_exhausted",
            remainingSecs: 7200,
            untilEpochMs: NOW + 2 * 3_600_000,
            source: "subscription five_hour 100%",
          },
        };
      }
      if (r.providerId === "p3") {
        return {
          ...r,
          budget: {
            action: "block",
            usage: [
              {
                scope: { kind: "provider", app: "claude", providerId: "p3" },
                period: "daily",
                spentUsd: 5.5,
                limitUsd: 5,
                percent: 110,
              },
              {
                scope: { kind: "provider", app: "claude", providerId: "p3" },
                period: "monthly",
                spentUsd: 20,
                limitUsd: 100,
                percent: 20,
              },
            ],
          },
        };
      }
      return r;
    });
    return {
      ...base,
      sharedBudgets: [
        {
          scope: { kind: "global" },
          period: "monthly",
          spentUsd: 42,
          limitUsd: 50,
          percent: 84,
        },
      ],
    };
  }

  it("shows cooldown, quota demotion and budget per row from the one call", async () => {
    api.getDashboard.mockResolvedValue(withRouting());
    render(
      <QueryClientProvider client={client}>
        <Shell />
      </QueryClientProvider>,
    );
    await flush();

    expect(api.getDashboard).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId("health-cooldown-claude:p1")).toHaveTextContent(
      "Rate-limited, 1 m 30 s left",
    );
    expect(screen.getByTestId("health-quota-claude:p2")).toHaveTextContent(
      /^Quota used up, resets /,
    );
    const budget = screen.getByTestId("health-budget-claude:p3");
    expect(budget).toHaveTextContent("Today$5.50 / $5.00");
    expect(budget).toHaveTextContent("This month$20.00 / $100.00");
    expect(budget).toHaveTextContent("Over budget: Block");
    expect(screen.getByTestId("health-budget-claude:p0")).toHaveTextContent(
      "—",
    );
    expect(screen.getByTestId("health-shared-budgets")).toHaveTextContent(
      "Shared budgetsAll appsThis month$42.00 / $50.00",
    );

    // The countdown ticks locally; nothing is refetched.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000);
    });
    expect(screen.getByTestId("health-cooldown-claude:p1")).toHaveTextContent(
      "Rate-limited, 1 m 00 s left",
    );
    await act(async () => {
      await vi.advanceTimersByTimeAsync(61_000);
    });
    expect(screen.queryByTestId("health-cooldown-claude:p1")).toBeNull();
    expect(screen.getByTestId("health-quota-claude:p2")).toBeInTheDocument();
    expect(api.getDashboard).toHaveBeenCalledTimes(1);
  });

  it("refreshes on budget-alert with one subscription", async () => {
    api.getDashboard.mockResolvedValue(dashboard());
    render(
      <QueryClientProvider client={client}>
        <Shell />
      </QueryClientProvider>,
    );
    await flush();
    expect(tauriListenerCount("budget-alert")).toBe(1);
    expect(screen.queryByTestId("health-shared-budgets")).toBeNull();

    api.getDashboard.mockResolvedValue(withRouting());
    await act(async () => {
      emitTauriEvent("budget-alert", {
        threshold: 100,
        usage: withRouting().rows.find((r) => r.budget)!.budget!.usage[0],
      });
    });
    await flush();
    expect(api.getDashboard).toHaveBeenCalledTimes(2);
    expect(screen.getByTestId("health-budget-claude:p3")).toHaveTextContent(
      "Over budget: Block",
    );
  });
});
