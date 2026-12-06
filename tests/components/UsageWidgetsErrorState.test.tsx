import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { UsageHero } from "@/components/usage/UsageHero";
import { UsageTrendChart } from "@/components/usage/UsageTrendChart";
import { ModelStatsTable } from "@/components/usage/ModelStatsTable";
import type { UsageRangeSelection } from "@/types/usage";

const useUsageSummaryByAppMock = vi.hoisted(() => vi.fn());
const useUsageTrendsMock = vi.hoisted(() => vi.fn());
const useModelStatsMock = vi.hoisted(() => vi.fn());

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, fallback?: string) =>
      typeof fallback === "string" ? fallback : key,
    i18n: { resolvedLanguage: "en", language: "en" },
  }),
}));

vi.mock("framer-motion", () => ({
  motion: {
    div: ({ children, initial, animate, transition, ...props }: any) => (
      <div {...props}>{children}</div>
    ),
  },
}));

vi.mock("@/lib/query/usage", () => ({
  useUsageSummaryByApp: (...args: unknown[]) =>
    useUsageSummaryByAppMock(...args),
  useUsageTrends: (...args: unknown[]) => useUsageTrendsMock(...args),
  useModelStats: (...args: unknown[]) => useModelStatsMock(...args),
}));

const range: UsageRangeSelection = { preset: "today" };

const failing = (refetch = vi.fn(() => Promise.resolve())) => ({
  data: undefined,
  isLoading: false,
  isError: true,
  error: { message: "db locked" },
  refetch,
});

describe("usage widgets error states", () => {
  beforeEach(() => {
    useUsageSummaryByAppMock.mockReset();
    useUsageTrendsMock.mockReset();
    useModelStatsMock.mockReset();
  });

  it("hero shows an error with retry instead of zero totals", () => {
    const refetch = vi.fn(() => Promise.resolve());
    useUsageSummaryByAppMock.mockReturnValue(failing(refetch));

    render(<UsageHero range={range} refreshIntervalMs={0} />);

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("db locked");
    expect(screen.queryByText("usage.totalRequests")).not.toBeInTheDocument();

    fireEvent.click(
      within(alert).getByRole("button", { name: "common.retry" }),
    );
    expect(refetch).toHaveBeenCalledTimes(1);
  });

  it("hero keeps cached totals and shows the stale note on refetch error", () => {
    useUsageSummaryByAppMock.mockReturnValue({
      data: [
        {
          appType: "claude",
          summary: {
            totalRequests: 4321,
            totalCost: "1.5",
            totalInputTokens: 10,
            totalOutputTokens: 20,
            totalCacheCreationTokens: 0,
            totalCacheReadTokens: 0,
            successRate: 100,
            realTotalTokens: 30,
            cacheHitRate: 0,
          },
        },
      ],
      isLoading: false,
      isError: true,
      error: "db locked",
      refetch: vi.fn(),
    });

    render(<UsageHero range={range} refreshIntervalMs={0} />);

    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("usage.staleData");
    expect(screen.getByText("4,321")).toBeInTheDocument();
  });

  it("trend chart shows an error with retry", () => {
    const refetch = vi.fn(() => Promise.resolve());
    useUsageTrendsMock.mockReturnValue(failing(refetch));

    render(
      <UsageTrendChart
        range={range}
        rangeLabel="Today"
        refreshIntervalMs={0}
      />,
    );

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("db locked");
    fireEvent.click(
      within(alert).getByRole("button", { name: "common.retry" }),
    );
    expect(refetch).toHaveBeenCalledTimes(1);
  });

  it("model stats table shows an error with retry", () => {
    const refetch = vi.fn(() => Promise.resolve());
    useModelStatsMock.mockReturnValue(failing(refetch));

    render(<ModelStatsTable range={range} refreshIntervalMs={0} />);

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("usage.queryFailed");
    expect(alert).toHaveTextContent("db locked");
    expect(screen.queryByRole("table")).not.toBeInTheDocument();
    fireEvent.click(
      within(alert).getByRole("button", { name: "common.retry" }),
    );
    expect(refetch).toHaveBeenCalledTimes(1);
  });
});
