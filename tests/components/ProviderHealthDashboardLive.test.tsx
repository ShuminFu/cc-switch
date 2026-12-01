import { act, fireEvent, render, screen } from "@testing-library/react";
import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useEnLocale } from "../utils/enLocale";
import { createTestQueryClient } from "../utils/testQueryClient";
import { seriousAxeViolations } from "../utils/axe";
import type { AppId } from "@/lib/api/types";
import type {
  ProviderHealthDashboard as Dashboard,
  ProviderHealthRow,
} from "@/lib/api/health";

const api = vi.hoisted(() => ({
  getDashboard: vi.fn(),
  resetCircuitBreaker: vi.fn(),
}));
// Every row renders one sparkline, so this counts row renders.
const sparklineRenders = vi.hoisted(() => ({ count: 0 }));

vi.mock("@/lib/api/health", () => ({
  healthApi: { getDashboard: () => api.getDashboard() },
}));
vi.mock("@/lib/api/failover", () => ({
  failoverApi: {
    resetCircuitBreaker: (...a: unknown[]) => api.resetCircuitBreaker(...a),
  },
}));
vi.mock("@/lib/api/vscode", () => ({ vscodeApi: {} }));
vi.mock("@/lib/query/queries", () => ({
  useSettingsQuery: () => ({ data: undefined }),
}));
vi.mock("@/components/health/HealthSparkline", () => ({
  HealthSparkline: () => {
    sparklineRenders.count += 1;
    return null;
  },
}));

import { ProviderHealthDashboard } from "@/components/health/ProviderHealthDashboard";

useEnLocale([
  "proxy.circuitState.retryIn",
  "proxy.circuitState.open",
  "proxy.circuitState.half_open",
  "proxy.circuitState.closed",
  "routing.budget.period.daily",
  "routing.budget.global",
  "healthDashboard.resetFor",
  "healthDashboard.budgetMeter",
  "healthDashboard.retry",
  "healthDashboard.loadFailed",
  "healthDashboard.sharedBudgets",
  "healthDashboard.cooldown",
  "apps.claude",
  "apps.codex",
]);

const NOW = new Date(2026, 10, 30, 12, 0, 0).getTime();

function row(
  appType: AppId,
  providerId: string,
  over: Partial<ProviderHealthRow> = {},
): ProviderHealthRow {
  return {
    appType,
    providerId,
    providerName: "Relay",
    isCurrent: false,
    baseUrl: null,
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
      requests: 1,
      errors: 0,
      errorRate: 0,
      p50LatencyMs: 100,
      p95LatencyMs: 200,
      ttftP50Ms: null,
      ttftP95Ms: null,
      sparkline: [],
    },
    ...over,
  };
}

// Same provider name in two apps: labels must still be unique.
const DASHBOARD: Dashboard = {
  proxyRunning: true,
  generatedAt: NOW,
  windowSecs: 86400,
  rows: [
    row("claude", "a", {
      state: "open",
      openReason: "rate_limited",
      nextRetryInSecs: 30,
      cooldown: {
        providerId: "a",
        kind: "rate_limited",
        remainingSecs: 90,
        untilEpochMs: NOW + 90_000,
        source: "retry-after: 90",
      },
      budget: {
        action: "block",
        usage: [
          {
            scope: { kind: "provider", app: "claude", providerId: "a" },
            period: "daily",
            spentUsd: 4,
            limitUsd: 5,
            percent: 80,
          },
        ],
      },
    }),
    row("codex", "a", { state: "half_open" }),
    row("codex", "b"),
  ],
  sharedBudgets: [
    {
      scope: { kind: "global" },
      period: "daily",
      spentUsd: 1,
      limitUsd: 10,
      percent: 10,
    },
  ],
};

let client: QueryClient;

function renderDashboard() {
  client = createTestQueryClient();
  return render(
    <QueryClientProvider client={client}>
      <ProviderHealthDashboard />
    </QueryClientProvider>,
  );
}

async function advance(ms: number) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

describe("health dashboard countdowns (CCS-1036)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(NOW);
    api.getDashboard.mockReset();
    sparklineRenders.count = 0;
  });
  afterEach(() => {
    client.clear();
    vi.useRealTimers();
  });

  it("the retry text counts down while no row re-renders", async () => {
    api.getDashboard.mockResolvedValue(DASHBOARD);
    renderDashboard();
    await advance(0);
    const retry = screen.getByTestId("health-retry-claude:a");
    expect(retry).toHaveTextContent("retry in 30s");
    const rowRenders = sparklineRenders.count;
    expect(rowRenders).toBeGreaterThan(0);

    await advance(3000);
    expect(retry).toHaveTextContent("retry in 27s");
    expect(screen.getByTestId("health-cooldown-claude:a")).toHaveTextContent(
      "1 m 27 s",
    );
    expect(sparklineRenders.count).toBe(rowRenders);
  });

  it("the error state's Retry refetches", async () => {
    api.getDashboard.mockRejectedValueOnce(new Error("ipc down"));
    renderDashboard();
    await advance(0);
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not load provider health.",
    );

    api.getDashboard.mockResolvedValue(DASHBOARD);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    });
    await advance(0);
    expect(api.getDashboard).toHaveBeenCalledTimes(2);
    expect(screen.getByTestId("provider-health-table")).toBeInTheDocument();
  });
});

describe("health dashboard labels and meters (CCS-1323)", () => {
  beforeEach(() => {
    api.getDashboard.mockReset();
    api.getDashboard.mockResolvedValue(DASHBOARD);
  });
  afterEach(() => client.clear());

  it("reset buttons have unique names; budgets are progressbars", async () => {
    renderDashboard();
    await screen.findByTestId("provider-health-table");
    const resets = screen
      .getAllByRole("button", { name: /^Reset breaker for/ })
      .map((b) => b.getAttribute("aria-label"));
    expect(resets).toEqual([
      "Reset breaker for Relay (Claude)",
      "Reset breaker for Relay (Codex)",
    ]);
    expect(new Set(resets).size).toBe(resets.length);

    const meter = screen.getByRole("progressbar", {
      name: "Budget for Relay: Today",
    });
    expect(meter).toHaveAttribute("aria-valuenow", "80");
    expect(
      screen.getByRole("group", { name: "Shared budgets" }),
    ).toContainElement(
      screen.getByRole("progressbar", { name: "Budget for All apps: Today" }),
    );
  });

  it("axe passes on a health view with data", async () => {
    renderDashboard();
    await screen.findByTestId("provider-health-table");
    expect(await seriousAxeViolations()).toEqual([]);
  });
});
