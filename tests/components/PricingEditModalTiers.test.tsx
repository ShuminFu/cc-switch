import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { PricingEditModal } from "@/components/usage/PricingEditModal";
import type { ModelPricing } from "@/types/usage";

const m = vi.hoisted(() => ({
  mutateAsync: vi.fn(),
  toastError: vi.fn(),
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: m.toastError, info: vi.fn() },
}));
vi.mock("@/lib/query/usage", () => ({
  useUpdateModelPricing: () => ({
    mutateAsync: m.mutateAsync,
    isPending: false,
  }),
}));
vi.mock("@/lib/api/usage", () => ({
  usageApi: {
    repriceModelHistory: vi
      .fn()
      .mockResolvedValue({ rows: 0, oldTotalUsd: "0", newTotalUsd: "0" }),
  },
}));
vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    children,
    footer,
  }: {
    children: React.ReactNode;
    footer?: React.ReactNode;
  }) => (
    <div>
      {children}
      {footer}
    </div>
  ),
}));

const sonnet: ModelPricing = {
  modelId: "claude-sonnet-4-5",
  displayName: "Sonnet",
  inputCostPerMillion: "3",
  outputCostPerMillion: "15",
  cacheReadCostPerMillion: "0.3",
  cacheCreationCostPerMillion: "3.75",
  longContextThreshold: 200000,
  longContextInputCostPerMillion: "6",
  longContextOutputCostPerMillion: "22.5",
  cacheCreation1hCostPerMillion: "6",
};

const renderModal = (model: ModelPricing) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <PricingEditModal open model={model} onClose={vi.fn()} />
    </QueryClientProvider>,
  );

const submit = () =>
  fireEvent.submit(document.getElementById("pricing-form") as HTMLFormElement);

describe("PricingEditModal tiers (USE-11)", () => {
  beforeEach(() => {
    m.mutateAsync.mockReset().mockResolvedValue(undefined);
    m.toastError.mockReset();
  });

  it("shows the stored tiers and submits them", async () => {
    renderModal(sonnet);
    expect(screen.getByDisplayValue("200000")).toBeInTheDocument();
    fireEvent.change(document.getElementById("longContextOutputCost")!, {
      target: { value: "30" },
    });
    submit();
    await waitFor(() => expect(m.mutateAsync).toHaveBeenCalled());
    expect(m.mutateAsync.mock.calls[0][0].tiers).toEqual({
      cacheCreation1hCost: "6",
      longContextThreshold: 200000,
      longContextInputCost: "6",
      longContextOutputCost: "30",
    });
  });

  it("sends blanks (use the default) when a model has no tiers", async () => {
    renderModal({
      ...sonnet,
      longContextThreshold: null,
      longContextInputCostPerMillion: null,
      longContextOutputCostPerMillion: null,
      cacheCreation1hCostPerMillion: null,
    });
    submit();
    await waitFor(() => expect(m.mutateAsync).toHaveBeenCalled());
    expect(m.mutateAsync.mock.calls[0][0].tiers).toEqual({
      cacheCreation1hCost: "",
      longContextThreshold: null,
      longContextInputCost: "",
      longContextOutputCost: "",
    });
  });

  it("rejects a non-integer threshold and a negative tier price", () => {
    renderModal(sonnet);
    fireEvent.change(document.getElementById("longContextThreshold")!, {
      target: { value: "1.5" },
    });
    submit();
    expect(m.mutateAsync).not.toHaveBeenCalled();
    expect(m.toastError).toHaveBeenCalled();

    fireEvent.change(document.getElementById("longContextThreshold")!, {
      target: { value: "200000" },
    });
    fireEvent.change(document.getElementById("cacheCreation1hCost")!, {
      target: { value: "-1" },
    });
    submit();
    expect(m.mutateAsync).not.toHaveBeenCalled();
  });
});
