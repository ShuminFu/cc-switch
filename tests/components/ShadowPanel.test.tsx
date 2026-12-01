import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type {
  AppPolicy,
  RoutingPolicy,
  ShadowCandidateReport,
} from "@/types/routing";
import { makeAppPolicy } from "../utils/routingPolicy";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

const policy: RoutingPolicy = {
  globalBudget: {},
  globalBudgetAction: "warn",
  apps: {
    claude: makeAppPolicy({
      shadow: [{ providerId: "b", percent: 20 }],
    }),
  },
};

const report: ShadowCandidateReport = {
  providerId: "b",
  samples: 4,
  errors: 1,
  skipped: 0,
  avgPrimaryLatencyMs: 120,
  avgShadowLatencyMs: 1480.4,
  primaryCostUsd: 0.01,
  shadowCostUsd: 0.004,
  costedSamples: 3,
  avgSimilarity: 0.62,
  recent: [],
};

const setAppPolicy = vi.fn(
  async (_appType: string, _policy: AppPolicy) => undefined,
);

vi.mock("@/lib/api/routing", () => ({
  routingApi: {
    getPolicy: vi.fn(async () => policy),
    setAppPolicy: (appType: string, p: AppPolicy) => setAppPolicy(appType, p),
    getShadowReport: vi.fn(async () => [report]),
    clearShadowReport: vi.fn(async () => undefined),
    exportShadowSamples: (appType: string) => exportShadowSamples(appType),
  },
}));

const exportShadowSamples = vi.fn(
  async (_appType: string): Promise<string | null> => "/tmp/shadow.csv",
);

import ShadowPanel, {
  cleanShares,
  totalPercent,
} from "@/components/proxy/routing/ShadowPanel";

describe("ShadowPanel (CCS-712)", () => {
  useEnLocale(["routing.shadow", "routing.save", "routing.saved"]);

  it("cleans shares and sums percentages", () => {
    const shares = cleanShares([
      { providerId: "a", percent: 150 },
      { providerId: "", percent: 10 },
      { providerId: "b", percent: 0 },
      { providerId: "c", percent: 5 },
    ]);
    expect(shares).toEqual([
      { providerId: "a", percent: 100 },
      { providerId: "c", percent: 5 },
    ]);
    expect(totalPercent(shares)).toBe(105);
  });

  it("shows the comparison report and saves a live split", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ShadowPanel
          appType="claude"
          providers={[
            { id: "a", name: "Primary" },
            { id: "b", name: "Candidate" },
          ]}
          proxyRunning
        />
      </QueryClientProvider>,
    );
    const row = await screen.findByTestId("shadow-row");
    expect(row).toHaveTextContent("Candidate");
    expect(row).toHaveTextContent("4 (1 errors, 0 skipped)");
    expect(row).toHaveTextContent("1480 vs 120");
    expect(row).toHaveTextContent("$0.0040 vs $0.0100");
    expect(row).toHaveTextContent("62%");

    fireEvent.click(
      screen.getByRole("button", { name: "Add split candidate" }),
    );
    const selects = screen.getAllByLabelText("Candidate");
    fireEvent.change(selects[selects.length - 1], { target: { value: "b" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(setAppPolicy).toHaveBeenCalled());
    expect(setAppPolicy.mock.calls[0][0]).toBe("claude");
    const saved = setAppPolicy.mock.calls[0][1];
    expect(saved.shadow).toEqual([{ providerId: "b", percent: 20 }]);
    expect(saved.split).toEqual([{ providerId: "b", percent: 10 }]);
  });

  it("shows the stored report with the proxy stopped and exports it (CCS-1310)", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ShadowPanel
          appType="claude"
          providers={[{ id: "b", name: "Candidate" }]}
          proxyRunning={false}
        />
      </QueryClientProvider>,
    );
    expect(await screen.findByTestId("shadow-row")).toHaveTextContent(
      "Candidate",
    );
    expect(screen.getByText("Comparison (stored samples)")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Export CSV" }));
    await waitFor(() =>
      expect(exportShadowSamples).toHaveBeenCalledWith("claude"),
    );
  });
});
