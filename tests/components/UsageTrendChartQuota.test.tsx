import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { UsageTrendChart } from "@/components/usage/UsageTrendChart";

const useQuotaWindowsMock = vi.hoisted(() => vi.fn());

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: unknown) =>
      typeof opts === "object" && opts ? `${key}:${JSON.stringify(opts)}` : key,
    i18n: { resolvedLanguage: "en", language: "en" },
  }),
}));

const now = Math.floor(Date.now() / 1000);
const hourStart = now - (now % 3600);

vi.mock("@/lib/query/usage", () => ({
  useUsageTrends: () => ({
    isLoading: false,
    isError: false,
    data: Array.from({ length: 24 }, (_, i) => ({
      date: new Date((hourStart - (23 - i) * 3600) * 1000).toISOString(),
      requestCount: 1,
      totalCost: "0.1",
      totalTokens: 10,
      totalInputTokens: 5,
      totalOutputTokens: 5,
      totalCacheCreationTokens: 0,
      totalCacheReadTokens: 0,
    })),
  }),
}));

vi.mock("@/lib/query/usageInsights", () => ({
  useQuotaWindows: (...args: unknown[]) => useQuotaWindowsMock(...args),
}));

vi.mock("@/components/usage/useMoneyFormatter", () => ({
  useMoneyFormatter: () => (usd: unknown) => `$${Number(usd).toFixed(2)}`,
  useDisplayCurrency: () => ({
    currency: "USD",
    convert: (usd: number) => usd,
    format: (amount: number, digits = 2) => `$${amount.toFixed(digits)}`,
  }),
}));

describe("UsageTrendChart quota overlay", () => {
  it("lists the current quota window with its spend", () => {
    useQuotaWindowsMock.mockReturnValue({
      data: [
        {
          appType: "claude",
          tier: "five_hour",
          startTs: hourStart - 3 * 3600,
          endTs: hourStart + 2 * 3600,
          current: true,
          utilization: 64.4,
          spendUsd: "3.250000",
        },
      ],
    });
    render(
      <UsageTrendChart
        range={{ preset: "today" }}
        rangeLabel="today"
        appType="claude"
        refreshIntervalMs={0}
      />,
    );
    const legend = screen.getByTestId("quota-overlay-legend");
    expect(legend.textContent).toContain('"percent":64');
    expect(legend.textContent).toContain('"spend":"$3.25"');
    expect(useQuotaWindowsMock.mock.calls[0][0]).toBe("claude");
  });

  it("shows no legend without cached quota", () => {
    useQuotaWindowsMock.mockReturnValue({ data: [] });
    render(
      <UsageTrendChart
        range={{ preset: "today" }}
        rangeLabel="today"
        refreshIntervalMs={0}
      />,
    );
    expect(screen.queryByTestId("quota-overlay-legend")).toBeNull();
  });
});
