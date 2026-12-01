import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { MonthForecastStat } from "@/components/usage/MonthForecast";

const useMonthForecastMock = vi.hoisted(() => vi.fn());

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts ? `${key}:${JSON.stringify(opts)}` : key,
  }),
}));

vi.mock("@/components/usage/useMoneyFormatter", () => ({
  useMoneyFormatter: () => (usd: unknown) => `$${Number(usd).toFixed(2)}`,
}));

vi.mock("@/lib/query/usageInsights", () => ({
  useMonthForecast: (...args: unknown[]) => useMonthForecastMock(...args),
}));

describe("MonthForecastStat", () => {
  it("shows month-to-date spend and the projection", () => {
    useMonthForecastMock.mockReturnValue({
      data: {
        month: "2026-12",
        monthToDateUsd: "12.500000",
        forecastUsd: "310.000000",
        dailyRunRateUsd: "10.000000",
        daysInMonth: 31,
        basisDays: 7,
        weekdayAdjusted: true,
      },
    });
    render(<MonthForecastStat appType="codex" refreshIntervalMs={30000} />);
    expect(screen.getByText("$12.50")).toBeInTheDocument();
    expect(
      screen.getByText(/usageInsights\.forecast\.projected.*\$310\.00/),
    ).toBeInTheDocument();
    const box = screen.getByTestId("month-forecast");
    expect(box.getAttribute("title")).toContain("weekdayAdjusted");
    expect(useMonthForecastMock.mock.calls[0][0]).toMatchObject({
      appType: "codex",
    });
  });

  it("renders nothing until data arrives", () => {
    useMonthForecastMock.mockReturnValue({ data: undefined });
    const { container } = render(<MonthForecastStat refreshIntervalMs={0} />);
    expect(container).toBeEmptyDOMElement();
  });
});
