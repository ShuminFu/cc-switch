/**
 * Health dashboard sort, state filter, "use this provider" and CSV export
 * (CCS-1319).
 */
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type {
  ProviderHealthDashboard as Dashboard,
  ProviderHealthRow,
} from "@/lib/api/health";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

const api = vi.hoisted(() => ({
  getDashboard: vi.fn(),
  switchProvider: vi.fn(),
  copy: vi.fn(),
  confirmSwitch: vi.fn(),
}));

vi.mock("@/lib/api/health", () => ({
  healthApi: { getDashboard: () => api.getDashboard() },
}));
vi.mock("@/lib/api/system", () => ({
  systemApi: { copyTextToClipboard: (text: string) => api.copy(text) },
}));
vi.mock("@/lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/api")>()),
  providersApi: {
    switch: (id: string, app: string) => api.switchProvider(id, app),
  },
}));
vi.mock("@/lib/switchPreviewGate", () => ({
  confirmSwitch: (...args: unknown[]) => api.confirmSwitch(...args),
}));
vi.mock("@/lib/query/queries", () => ({
  useSettingsQuery: () => ({ data: { switchPreviewMode: "always" } }),
}));

import { ProviderHealthDashboard } from "@/components/health/ProviderHealthDashboard";
import {
  healthRowsToCsv,
  nextSort,
  sortHealthRows,
} from "@/components/health/healthDashboardModel";

function row(
  id: string,
  stats: Partial<ProviderHealthRow["stats"]>,
  over: Partial<ProviderHealthRow> = {},
): ProviderHealthRow {
  return {
    appType: "claude",
    providerId: id,
    providerName: `Provider ${id}`,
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
      requests: 10,
      errors: 0,
      errorRate: 0,
      p50LatencyMs: 100,
      p95LatencyMs: 200,
      ttftP50Ms: 50,
      ttftP95Ms: 80,
      sparkline: [],
      ...stats,
    },
    ...over,
  };
}

const ROWS: ProviderHealthRow[] = [
  row("a", { p50LatencyMs: 300, errorRate: 0.2 }, { isCurrent: true }),
  row("b", { p50LatencyMs: 100, errorRate: 0.5 }, { state: "open" }),
  row("c", { p50LatencyMs: null, errorRate: 0 }, { state: "half_open" }),
  row(
    "d",
    { p50LatencyMs: 200, errorRate: 0.1 },
    {
      cooldown: {
        untilEpochMs: Date.now() + 600_000,
        source: "429",
      } as ProviderHealthRow["cooldown"],
    },
  ),
];

const dashboard = (): Dashboard => ({
  proxyRunning: true,
  generatedAt: 0,
  windowSecs: 86400,
  rows: ROWS,
  sharedBudgets: [],
});

const names = () =>
  screen
    .getAllByTestId(/^health-row-/)
    .map((el) =>
      el.getAttribute("data-testid")!.replace("health-row-claude:", ""),
    );

function renderDashboard() {
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderHealthDashboard />
    </QueryClientProvider>,
  );
}

describe("health dashboard actions (CCS-1319)", () => {
  useEnLocale([
    "healthDashboard.colLatency",
    "healthDashboard.colErrorRate",
    "healthDashboard.copyCsv",
    "healthDashboard.stateFilter.open",
    "healthDashboard.stateFilter.half_open",
    "healthDashboard.stateFilter.cooldown",
    "healthDashboard.useProviderFor",
  ]);

  beforeEach(() => {
    localStorage.clear();
    Object.values(api).forEach((fn) => fn.mockReset());
    api.getDashboard.mockResolvedValue(dashboard());
    api.copy.mockResolvedValue(undefined);
    api.switchProvider.mockResolvedValue({ warnings: [] });
  });

  it("sorts by latency with aria-sort and remembers the choice", async () => {
    renderDashboard();
    await screen.findByTestId("provider-health-table");
    expect(names()).toEqual(["a", "b", "c", "d"]);
    const head = screen.getByTestId("health-sort-latency");
    expect(head.getAttribute("aria-sort")).toBe("none");

    fireEvent.click(within(head).getByRole("button"));
    expect(head.getAttribute("aria-sort")).toBe("ascending");
    // Rows without a value come last.
    expect(names()).toEqual(["b", "d", "a", "c"]);

    fireEvent.click(within(head).getByRole("button"));
    expect(head.getAttribute("aria-sort")).toBe("descending");
    expect(names()).toEqual(["a", "d", "b", "c"]);
    expect(
      screen.getByTestId("health-sort-errorRate").getAttribute("aria-sort"),
    ).toBe("none");
    expect(
      JSON.parse(localStorage.getItem("cc-switch:health-dashboard-sort")!),
    ).toEqual({ key: "latency", dir: "descending" });

    fireEvent.click(within(head).getByRole("button"));
    expect(head.getAttribute("aria-sort")).toBe("none");
    expect(localStorage.getItem("cc-switch:health-dashboard-sort")).toBeNull();
  });

  it("restores the saved sort", async () => {
    localStorage.setItem(
      "cc-switch:health-dashboard-sort",
      JSON.stringify({ key: "errorRate", dir: "descending" }),
    );
    renderDashboard();
    await screen.findByTestId("provider-health-table");
    expect(names()).toEqual(["b", "a", "d", "c"]);
    expect(
      screen.getByTestId("health-sort-errorRate").getAttribute("aria-sort"),
    ).toBe("descending");
  });

  it("filters by state chips", async () => {
    renderDashboard();
    await screen.findByTestId("provider-health-table");
    const open = screen.getByRole("button", { name: "Open" });
    fireEvent.click(open);
    expect(open.getAttribute("aria-pressed")).toBe("true");
    expect(names()).toEqual(["b"]);
    fireEvent.click(screen.getByRole("button", { name: "Cooldown" }));
    expect(names()).toEqual(["b", "d"]);
    fireEvent.click(open);
    fireEvent.click(screen.getByRole("button", { name: "Cooldown" }));
    fireEvent.click(screen.getByRole("button", { name: "Half-open" }));
    expect(names()).toEqual(["c"]);
  });

  it("switches to a provider only after the preview gate confirms", async () => {
    renderDashboard();
    await screen.findByTestId("provider-health-table");
    // The current provider has no switch action.
    expect(
      screen.queryByRole("button", { name: "Use Provider a for claude" }),
    ).toBeNull();

    api.confirmSwitch.mockResolvedValueOnce(false);
    fireEvent.click(screen.getByRole("button", { name: /Use Provider b for/ }));
    await waitFor(() => expect(api.confirmSwitch).toHaveBeenCalledTimes(1));
    expect(api.confirmSwitch).toHaveBeenCalledWith(
      "always",
      "claude",
      "b",
      "Provider b",
    );
    expect(api.switchProvider).not.toHaveBeenCalled();

    api.confirmSwitch.mockResolvedValueOnce(true);
    fireEvent.click(screen.getByRole("button", { name: /Use Provider b for/ }));
    await waitFor(() =>
      expect(api.switchProvider).toHaveBeenCalledWith("b", "claude"),
    );
  });

  it("copies the visible rows as CSV", async () => {
    renderDashboard();
    await screen.findByTestId("provider-health-table");
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    fireEvent.click(screen.getByRole("button", { name: "Copy as CSV" }));
    await waitFor(() => expect(api.copy).toHaveBeenCalledTimes(1));
    expect(api.copy.mock.calls[0][0]).toBe(
      "provider,provider_id,app,state,current,latency_p50_ms,latency_p95_ms,ttft_p50_ms,error_rate,requests,errors,base_url\n" +
        "Provider b,b,claude,open,false,100,200,50,0.5,10,0,\n",
    );
  });
});

describe("health dashboard model", () => {
  it("quotes CSV cells that need it", () => {
    const csv = healthRowsToCsv([
      row("x", {}, { providerName: 'Relay, "EU"', baseUrl: "https://a" }),
    ]);
    expect(csv.split("\n")[1]).toBe(
      '"Relay, ""EU""",x,claude,closed,false,100,200,50,0,10,0,https://a',
    );
  });

  it("cycles the sort and orders TTFT", () => {
    expect(nextSort(null, "ttft")).toEqual({ key: "ttft", dir: "ascending" });
    expect(nextSort({ key: "latency", dir: "descending" }, "ttft")).toEqual({
      key: "ttft",
      dir: "ascending",
    });
    const sorted = sortHealthRows(
      [row("1", { ttftP50Ms: 90 }), row("2", { ttftP50Ms: 10 })],
      { key: "ttft", dir: "ascending" },
    );
    expect(sorted.map((r) => r.providerId)).toEqual(["2", "1"]);
  });
});
