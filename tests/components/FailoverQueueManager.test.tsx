import { describe, expect, it, vi, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const updateSortOrder = vi.fn();
vi.mock("@/lib/api", async (orig) => {
  const actual = await orig<typeof import("@/lib/api")>();
  return {
    ...actual,
    providersApi: {
      ...actual.providersApi,
      updateSortOrder: (...args: unknown[]) => updateSortOrder(...args),
    },
  };
});

const queue = [
  { providerId: "a", providerName: "Alpha", sortIndex: 0 },
  { providerId: "c", providerName: "Gamma", sortIndex: 2 },
];
vi.mock("@/lib/query/failover", () => ({
  useFailoverQueue: () => ({ data: queue, isLoading: false, error: null }),
  useAvailableProvidersForFailover: () => ({ data: [], isLoading: false }),
  useAddToFailoverQueue: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useRemoveFromFailoverQueue: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useAutoFailoverEnabled: () => ({ data: true }),
  useSetAutoFailoverEnabled: () => ({ mutate: vi.fn(), isPending: false }),
}));

vi.mock("@/lib/query/queries", () => ({
  useProvidersQuery: () => ({
    data: {
      currentProviderId: "a",
      providers: {
        a: { id: "a", name: "Alpha", settingsConfig: {}, sortIndex: 0 },
        b: { id: "b", name: "Beta", settingsConfig: {}, sortIndex: 1 },
        c: { id: "c", name: "Gamma", settingsConfig: {}, sortIndex: 2 },
      },
    },
  }),
}));

import { FailoverQueueManager } from "@/components/proxy/FailoverQueueManager";

describe("FailoverQueueManager reorder (UX-17)", () => {
  beforeEach(() => updateSortOrder.mockReset().mockResolvedValue(true));

  it("moving a queued provider up places it before the previous queued one", async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <FailoverQueueManager appType="claude" />
      </QueryClientProvider>,
    );
    const upButtons = screen.getAllByRole("button", { name: /上移|move up/i });
    expect(upButtons[0]).toBeDisabled();
    fireEvent.click(upButtons[1]);

    await waitFor(() => expect(updateSortOrder).toHaveBeenCalledTimes(1));
    expect(updateSortOrder).toHaveBeenCalledWith(
      [
        { id: "c", sortIndex: 0 },
        { id: "a", sortIndex: 1 },
        { id: "b", sortIndex: 2 },
      ],
      "claude",
    );
  });
});
