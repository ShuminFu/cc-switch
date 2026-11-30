import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type { RoutingPolicy } from "@/types/routing";

const policy: RoutingPolicy = {
  globalBudget: {},
  globalBudgetAction: "warn",
  apps: {
    claude: {
      budget: {},
      budgetAction: "warn",
      providerBudgets: {},
      rules: [
        {
          name: "large models",
          enabled: true,
          when: { model: "*-large" },
          providers: ["a"],
        },
      ],
      aliases: [],
    },
  },
};

const preview = vi.fn(async () => ({
  candidates: [
    { providerId: "a", providerName: "A", outboundModel: "model-large" },
  ],
  explanation: "routed to A because rule 1 'large models' (providers A)",
}));

vi.mock("@/lib/api/routing", () => ({
  routingApi: {
    getPolicy: vi.fn(async () => policy),
    setPolicy: vi.fn(async () => undefined),
    preview: (...args: unknown[]) => preview(...(args as [])),
  },
}));

import {
  RulesEditor,
  emptyRule,
  moveRule,
} from "@/components/proxy/routing/RulesEditor";

describe("RulesEditor (CCS-702)", () => {
  it("moves rules within bounds", () => {
    expect(moveRule([1, 2, 3], 0, 1)).toEqual([2, 1, 3]);
    expect(moveRule([1, 2, 3], 0, -1)).toEqual([1, 2, 3]);
    expect(emptyRule().enabled).toBe(true);
  });

  it("shows stored rules and previews a sample request", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <QueryClientProvider client={client}>
        <RulesEditor
          appType="claude"
          providers={[
            { id: "a", name: "A" },
            { id: "b", name: "B" },
          ]}
        />
      </QueryClientProvider>,
    );
    await waitFor(() =>
      expect(screen.getByDisplayValue("large models")).toBeInTheDocument(),
    );
    fireEvent.change(screen.getByLabelText("routing.preview.model"), {
      target: { value: "model-large" },
    });
    fireEvent.click(screen.getByText("routing.preview.run"));
    await waitFor(() =>
      expect(screen.getByTestId("routing-preview-result")).toHaveTextContent(
        "routed to A because rule 1",
      ),
    );
    expect(preview).toHaveBeenCalledWith(
      "claude",
      expect.objectContaining({ model: "model-large" }),
    );
  });
});
