import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type { AppPolicy, RoutingPolicy } from "@/types/routing";
import { makeAppPolicy } from "../utils/routingPolicy";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

const policy: RoutingPolicy = {
  globalBudget: {},
  globalBudgetAction: "warn",
  apps: {
    claude: makeAppPolicy({
      balanceThresholds: { a: { minBalance: 5, action: "block" } },
    }),
  },
};

const setAppPolicy = vi.fn(
  async (_appType: string, _policy: AppPolicy) => undefined,
);

vi.mock("@/lib/api/routing", () => ({
  routingApi: {
    getPolicy: vi.fn(async () => policy),
    setAppPolicy: (appType: string, p: AppPolicy) => setAppPolicy(appType, p),
  },
}));

import {
  BalanceThresholdsPanel,
  draftToThreshold,
} from "@/components/proxy/routing/BalanceThresholdsPanel";

describe("BalanceThresholdsPanel (CCS-1307)", () => {
  useEnLocale([
    "routing.balance",
    "routing.limits.noProviders",
    "routing.save",
    "routing.saved",
  ]);

  it("parses thresholds; blank, zero or invalid means none", () => {
    expect(draftToThreshold({ minBalance: "", action: "demote" })).toBeNull();
    expect(draftToThreshold({ minBalance: "0", action: "demote" })).toBeNull();
    expect(draftToThreshold({ minBalance: "x", action: "block" })).toBeNull();
    expect(draftToThreshold({ minBalance: " 2.5 ", action: "block" })).toEqual({
      minBalance: 2.5,
      action: "block",
    });
  });

  it("shows stored thresholds and saves edits", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <BalanceThresholdsPanel
          appType="claude"
          providers={[
            { id: "a", name: "A" },
            { id: "b", name: "B" },
          ]}
        />
      </QueryClientProvider>,
    );
    const a = await screen.findByLabelText("Minimum balance of A");
    await waitFor(() => expect(a).toHaveValue("5"));
    expect(
      screen.getByLabelText("What happens below the threshold of A"),
    ).toHaveValue("block");

    fireEvent.change(screen.getByLabelText("Minimum balance of B"), {
      target: { value: "10" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(setAppPolicy).toHaveBeenCalled());
    expect(setAppPolicy.mock.calls[0][0]).toBe("claude");
    expect(setAppPolicy.mock.calls[0][1].balanceThresholds).toEqual({
      a: { minBalance: 5, action: "block" },
      b: { minBalance: 10, action: "demote" },
    });
  });
});
