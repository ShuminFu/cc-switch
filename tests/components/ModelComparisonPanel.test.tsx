import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ModelComparisonPanel } from "@/components/usage/ModelComparisonPanel";

const useWhatIfMock = vi.hoisted(() => vi.fn());

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

vi.mock("@/lib/query/usage", () => ({
  useModelPricing: () => ({
    data: [{ modelId: "cheap-model", displayName: "Cheap" }],
  }),
}));

vi.mock("@/lib/query/usageInsights", () => ({
  useWhatIf: (...args: unknown[]) => useWhatIfMock(...args),
}));

vi.mock("@/components/usage/useMoneyFormatter", () => ({
  useMoneyFormatter: () => (usd: unknown) => `$${Number(usd).toFixed(2)}`,
}));

describe("ModelComparisonPanel", () => {
  it("shows actual, list-price and cache-savings figures and scenarios", () => {
    useWhatIfMock.mockReturnValue({
      isLoading: false,
      isError: false,
      data: {
        actualCostUsd: "10.000000",
        currentListCostUsd: "9.000000",
        unpricedTokens: 0,
        tokens: {
          freshInput: 1,
          output: 1,
          cacheRead: 1,
          cacheCreation: 0,
          cacheCreation1h: 0,
        },
        cacheSavingsUsd: "4.500000",
        scenarios: [
          {
            model: "cheap-model",
            priced: true,
            costUsd: "3.000000",
            deltaUsd: "-6.000000",
          },
          { model: "ghost", priced: false, costUsd: null, deltaUsd: null },
        ],
      },
    });
    render(
      <ModelComparisonPanel range={{ preset: "30d" }} refreshIntervalMs={0} />,
    );
    expect(screen.getByText("$10.00")).toBeInTheDocument();
    expect(screen.getByText("$9.00")).toBeInTheDocument();
    expect(screen.getByText("$4.50")).toBeInTheDocument();
    expect(screen.getByText("$3.00")).toBeInTheDocument();
    expect(screen.getByText("−$6.00")).toBeInTheDocument();
    expect(screen.getByText("usage.unpriced")).toBeInTheDocument();
  });
});
