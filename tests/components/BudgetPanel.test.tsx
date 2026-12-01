import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { BudgetBar } from "@/components/proxy/routing/BudgetPanel";
import { appPolicy, parseUsd } from "@/components/proxy/routing/usePolicy";

describe("BudgetBar (CCS-701)", () => {
  it("shows spend against the limit and turns red when exhausted", () => {
    render(
      <BudgetBar
        usage={{
          scope: { kind: "global" },
          period: "daily",
          spentUsd: 10.5,
          limitUsd: 10,
          percent: 105,
        }}
      />,
    );
    expect(screen.getByText(/\$10\.50 \/ \$10\.00/)).toBeInTheDocument();
    const bar = screen.getByTestId("budget-bar").querySelector(".bg-red-500");
    expect(bar).not.toBeNull();
    expect((bar as HTMLElement).style.width).toBe("100%");
  });

  it("is a progressbar named by its scope and period (CCS-1323)", () => {
    render(
      <>
        <span id="scope">Relay</span>
        <BudgetBar
          scopeLabelId="scope"
          usage={{
            scope: { kind: "global" },
            period: "monthly",
            spentUsd: 4,
            limitUsd: 10,
            percent: 40,
          }}
        />
      </>,
    );
    const meter = screen.getByRole("progressbar", {
      name: "Relay routing.budget.period.monthly",
    });
    expect(meter).toHaveAttribute("aria-valuenow", "40");
  });
});

describe("policy helpers", () => {
  it("parses USD inputs; blank or non-positive means no limit", () => {
    expect(parseUsd("12.5")).toBe(12.5);
    expect(parseUsd(" ")).toBeNull();
    expect(parseUsd("-1")).toBeNull();
    expect(parseUsd("abc")).toBeNull();
  });

  it("fills app policy defaults", () => {
    const policy = appPolicy(
      { globalBudget: {}, globalBudgetAction: "warn", apps: {} },
      "claude",
    );
    expect(policy.budgetAction).toBe("warn");
    expect(policy.providerBudgets).toEqual({});
  });
});
