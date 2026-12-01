import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { FxHint } from "@/components/usage/FxHint";

const useFxConfigMock = vi.hoisted(() => vi.fn());

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    i18n: { resolvedLanguage: "en", language: "en" },
  }),
}));

vi.mock("@/lib/query/usageInsights", () => ({
  useFxConfig: () => useFxConfigMock(),
}));

const config = {
  displayCurrency: "USD",
  rates: { CNY: 8 },
  providerCurrencies: { "claude:p1": "CNY" },
  rateSource: "manual",
  ratesUpdatedAt: 1,
};

describe("FxHint", () => {
  it("converts a CNY balance into the display currency", () => {
    useFxConfigMock.mockReturnValue({ data: config });
    render(<FxHint amount={16} unit="CNY" providerKey="codex:x" />);
    expect(screen.getByTestId("fx-hint").textContent).toBe("≈ $2.00");
  });

  it("uses the provider billing currency when the unit is not a currency", () => {
    useFxConfigMock.mockReturnValue({ data: config });
    render(<FxHint amount={8} unit="credits" providerKey="claude:p1" />);
    expect(screen.getByTestId("fx-hint").textContent).toBe("≈ $1.00");
  });

  it("renders nothing when currencies match or a rate is missing", () => {
    useFxConfigMock.mockReturnValue({ data: config });
    const { container, rerender } = render(
      <FxHint amount={5} unit="USD" providerKey="claude:p1" />,
    );
    expect(container).toBeEmptyDOMElement();
    rerender(<FxHint amount={5} unit="EUR" providerKey="claude:p1" />);
    expect(container).toBeEmptyDOMElement();
  });
});
