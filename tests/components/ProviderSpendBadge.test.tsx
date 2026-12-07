import { render, screen } from "@testing-library/react";
import i18n from "i18next";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { ProviderSpendBadge } from "@/components/providers/ProviderSpendBadge";
import en from "@/i18n/locales/en.json";
import type { ProviderSpendStatus } from "@/types/usage";

const LAST_USED_AT = 1_773_576_000;

const spend = (
  overrides: Partial<ProviderSpendStatus> = {},
): ProviderSpendStatus => ({
  providerId: "p1",
  todayUsd: "0.420000",
  monthUsd: "12.300000",
  todayRequests: 7,
  lastUsedAt: LAST_USED_AT,
  dailyLimitUsd: null,
  monthlyLimitUsd: null,
  dailyExceeded: false,
  monthlyExceeded: false,
  ...overrides,
});

const badge = () => screen.getByText(/^Today /);

describe("ProviderSpendBadge", () => {
  beforeAll(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  afterAll(async () => {
    await i18n.changeLanguage("zh");
  });

  it("renders nothing without spend data", () => {
    const { container } = render(<ProviderSpendBadge />);
    expect(container).toBeEmptyDOMElement();
  });

  it("renders nothing when the month is empty and no limit is set", () => {
    const { container } = render(
      <ProviderSpendBadge
        spend={spend({ todayUsd: "0.000000", monthUsd: "0.000000" })}
      />,
    );
    expect(container).toBeEmptyDOMElement();
  });

  it("shows today and month spend with the request count and last use in the title", () => {
    render(<ProviderSpendBadge spend={spend()} />);

    expect(badge()).toHaveTextContent("Today $0.42 · Month $12.30");
    expect(badge()).toHaveAttribute("data-level", "plain");
    expect(badge()).toHaveAttribute(
      "title",
      `Requests today: 7 · Last used: ${new Date(
        LAST_USED_AT * 1000,
      ).toLocaleString("en-US")}`,
    );
  });

  it("shows a limit-only provider with zero usage against its limit", () => {
    render(
      <ProviderSpendBadge
        spend={spend({
          todayUsd: "0.000000",
          monthUsd: "0.000000",
          todayRequests: 0,
          lastUsedAt: null,
          monthlyLimitUsd: "20.000000",
        })}
      />,
    );

    expect(badge()).toHaveTextContent("Today $0.00 · Month $0.00 / $20.00");
    expect(badge()).toHaveAttribute("data-level", "plain");
    expect(badge()).toHaveAttribute(
      "title",
      "Requests today: 0 · Last used: —",
    );
  });

  it("turns amber at 80% of a limit", () => {
    render(
      <ProviderSpendBadge
        spend={spend({ todayUsd: "4.000000", dailyLimitUsd: "5.000000" })}
      />,
    );

    expect(badge()).toHaveTextContent("Today $4.00 / $5.00 · Month $12.30");
    expect(badge()).toHaveAttribute("data-level", "warning");
    expect(badge().className).toContain("text-amber-600");
  });

  it("stays plain below 80% of every limit", () => {
    render(
      <ProviderSpendBadge
        spend={spend({
          todayUsd: "3.990000",
          dailyLimitUsd: "5.000000",
          monthlyLimitUsd: "100.000000",
        })}
      />,
    );

    expect(badge()).toHaveTextContent(
      "Today $3.99 / $5.00 · Month $12.30 / $100.00",
    );
    expect(badge()).toHaveAttribute("data-level", "plain");
  });

  it("turns red and says so in the title when a limit is reached", () => {
    render(
      <ProviderSpendBadge
        spend={spend({
          monthlyLimitUsd: "10.000000",
          monthlyExceeded: true,
        })}
      />,
    );

    expect(badge()).toHaveTextContent("Today $0.42 · Month $12.30 / $10.00");
    expect(badge()).toHaveAttribute("data-level", "exceeded");
    expect(badge().className).toContain("text-red-600");
    expect(badge().getAttribute("title")).toMatch(
      /^Spending limit reached\nRequests today: 7 · /,
    );
  });
});
