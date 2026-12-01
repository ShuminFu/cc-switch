import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ProjectStatsTable } from "@/components/usage/ProjectStatsTable";

const useProjectStatsMock = vi.hoisted(() => vi.fn());

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { resolvedLanguage: "en", language: "en" },
  }),
}));

vi.mock("@/lib/query/usageInsights", () => ({
  useProjectStats: (...args: unknown[]) => useProjectStatsMock(...args),
}));

vi.mock("@/components/usage/useMoneyFormatter", () => ({
  useMoneyFormatter: () => (usd: unknown) => `$${Number(usd).toFixed(2)}`,
}));

describe("ProjectStatsTable", () => {
  it("lists projects by name with the unattributed group last", () => {
    useProjectStatsMock.mockReturnValue({
      isLoading: false,
      isError: false,
      data: [
        {
          project: "/home/u/site",
          displayName: "site",
          requestCount: 12,
          sessionCount: 2,
          totalTokens: 3400,
          totalCost: "1.500000",
          lastUsedAt: 1_700_000_000,
        },
        {
          project: null,
          displayName: null,
          requestCount: 3,
          sessionCount: 0,
          totalTokens: 10,
          totalCost: "0.010000",
          lastUsedAt: 0,
        },
      ],
    });
    render(
      <ProjectStatsTable
        range={{ preset: "7d" }}
        appType="claude"
        refreshIntervalMs={0}
      />,
    );
    expect(screen.getByText("site")).toBeInTheDocument();
    expect(screen.getByText("/home/u/site")).toBeInTheDocument();
    expect(screen.getByText("$1.50")).toBeInTheDocument();
    expect(
      screen.getByText("usageInsights.projects.unattributed"),
    ).toBeInTheDocument();
    expect(useProjectStatsMock.mock.calls[0][1]).toEqual({
      appType: "claude",
      providerName: undefined,
      model: undefined,
    });
  });

  it("shows the empty state", () => {
    useProjectStatsMock.mockReturnValue({
      isLoading: false,
      isError: false,
      data: [],
    });
    render(
      <ProjectStatsTable range={{ preset: "7d" }} refreshIntervalMs={0} />,
    );
    expect(screen.getByText("usage.noData")).toBeInTheDocument();
  });
});
