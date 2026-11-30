import { act, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { emitTauriEvent, tauriListenerCount } from "../msw/tauriMocks";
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

const APPS = ["claude", "codex", "gemini"];
const PER_APP = 10;

function row(
  appType: string,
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
