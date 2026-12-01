import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { SpendLimitBadge } from "@/components/providers/SpendLimitBadge";
import type { ProviderLimitStatus } from "@/types/usage";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key,
  }),
}));

let status: ProviderLimitStatus | undefined;
vi.mock("@/lib/query/usage", () => ({
  useProviderLimits: () => ({ data: status }),
}));

const base: ProviderLimitStatus = {
  providerId: "p",
  dailyUsage: "1.000000",
  dailyLimit: "5.00",
  dailyExceeded: false,
  monthlyUsage: "1.000000",
  monthlyLimit: undefined,
  monthlyExceeded: false,
};

describe("SpendLimitBadge (FEAT-11)", () => {
  it("renders nothing while under the limit", () => {
    status = base;
    const { container } = render(
      <SpendLimitBadge providerId="p" appType="claude" />,
    );
    expect(container).toBeEmptyDOMElement();
  });

  it("shows 'limit reached' with the daily spend in the tooltip", () => {
    status = { ...base, dailyUsage: "6.5", dailyExceeded: true };
    render(<SpendLimitBadge providerId="p" appType="claude" />);
    const badge = screen.getByRole("status");
    expect(badge).toHaveTextContent("provider.spendLimit.reached");
    expect(badge.getAttribute("title")).toContain(
      'provider.spendLimit.dailyTooltip:{"usage":"6.50","limit":"5.00"}',
    );
  });

  it("uses the monthly tooltip when only the monthly limit is reached", () => {
    status = {
      ...base,
      monthlyLimit: "20.00",
      monthlyUsage: "21",
      monthlyExceeded: true,
    };
    render(<SpendLimitBadge providerId="p" appType="claude" />);
    expect(screen.getByRole("status").getAttribute("title")).toContain(
      "provider.spendLimit.monthlyTooltip",
    );
  });
});
