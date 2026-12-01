import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ModelPricing } from "@/types/usage";
import { PricingConfigPanel } from "@/components/usage/PricingConfigPanel";
import { createTestQueryClient } from "../utils/testQueryClient";

const { proxyApiMock, usageApiMock, toastMock } = vi.hoisted(() => ({
  proxyApiMock: {
    getDefaultCostMultiplier: vi.fn(),
    getPricingModelSource: vi.fn(),
    setDefaultCostMultiplier: vi.fn(),
    setPricingModelSource: vi.fn(),
  },
  usageApiMock: {
    getModelPricing: vi.fn(),
    deleteModelPricing: vi.fn(),
  },
  toastMock: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("@/lib/api/proxy", () => ({ proxyApi: proxyApiMock }));
vi.mock("@/lib/api/usage", () => ({ usageApi: usageApiMock }));
vi.mock("sonner", () => ({ toast: toastMock }));
// The edit modal has its own tests (PricingEditModal.test.tsx).
vi.mock("@/components/usage/PricingEditModal", () => ({
  PricingEditModal: ({
    model,
    isNew,
    onClose,
  }: {
    model: ModelPricing;
    isNew: boolean;
    onClose: () => void;
  }) => (
    <div role="dialog" aria-label="pricing-edit">
      {isNew ? "new-model" : `editing:${model.modelId}`}
      <button onClick={onClose}>close-edit</button>
    </div>
  ),
}));

const sonnet: ModelPricing = {
  modelId: "claude-sonnet-4",
  displayName: "Sonnet 4",
  inputCostPerMillion: "3",
  outputCostPerMillion: "15",
  cacheReadCostPerMillion: "0.3",
  cacheCreationCostPerMillion: "3.75",
};

function renderPanel() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <PricingConfigPanel />
    </QueryClientProvider>,
  );
}

const multipliers = () => screen.getAllByRole("spinbutton");

describe("PricingConfigPanel (QA-09)", () => {
  beforeEach(() => {
    Element.prototype.scrollIntoView ??= vi.fn();
    proxyApiMock.getDefaultCostMultiplier.mockImplementation(
      async (app: string) => (app === "codex" ? "1.5" : "1"),
    );
    proxyApiMock.getPricingModelSource.mockImplementation(
      async (app: string) => (app === "gemini" ? "request" : "response"),
    );
    proxyApiMock.setDefaultCostMultiplier.mockResolvedValue(undefined);
    proxyApiMock.setPricingModelSource.mockResolvedValue(undefined);
    usageApiMock.getModelPricing.mockResolvedValue([sonnet]);
    usageApiMock.deleteModelPricing.mockResolvedValue(undefined);
  });

  it("loads per-app defaults and the model price table", async () => {
    renderPanel();

    expect(await screen.findByText("claude-sonnet-4")).toBeInTheDocument();
    expect(screen.getByText("$15")).toBeInTheDocument();
    await waitFor(() => expect(multipliers()).toHaveLength(4));
    expect(multipliers().map((i) => (i as HTMLInputElement).value)).toEqual([
      "1",
      "1.5",
      "1",
      "1",
    ]);
    const comboboxes = screen.getAllByRole("combobox");
    expect(comboboxes[2]).toHaveTextContent(
      "settings.globalProxy.pricingModelSourceRequest",
    );
    // UX-08: no Save button; nothing is saved until something changes
    expect(screen.queryByRole("button", { name: "common.save" })).toBeNull();
    expect(proxyApiMock.setDefaultCostMultiplier).not.toHaveBeenCalled();
  });

  it("auto-saves the apps whose multiplier or model source changed (UX-08)", async () => {
    renderPanel();
    await waitFor(() => expect(multipliers()).toHaveLength(4));

    fireEvent.change(multipliers()[0], { target: { value: "2.5" } });
    await userEvent.click(screen.getAllByRole("combobox")[1]);
    await userEvent.click(
      await screen.findByRole("option", {
        name: "settings.globalProxy.pricingModelSourceRequest",
      }),
    );

    await waitFor(() =>
      expect(screen.getByRole("status")).toHaveTextContent(
        "common.autoSave.saved",
      ),
    );
    expect(proxyApiMock.setDefaultCostMultiplier).toHaveBeenCalledWith(
      "claude",
      "2.5",
    );
    expect(proxyApiMock.setPricingModelSource).toHaveBeenCalledWith(
      "codex",
      "request",
    );
    // unchanged apps are not rewritten
    expect(proxyApiMock.setDefaultCostMultiplier).toHaveBeenCalledTimes(2);
    expect(proxyApiMock.setDefaultCostMultiplier).not.toHaveBeenCalledWith(
      "gemini",
      expect.anything(),
    );
  });

  it("marks an empty or invalid multiplier and does not save it (UX-08)", async () => {
    const { unmount } = renderPanel();
    await waitFor(() => expect(multipliers()).toHaveLength(4));

    fireEvent.change(multipliers()[1], { target: { value: "" } });
    expect(multipliers()[1]).toHaveAttribute("aria-invalid", "true");
    expect(multipliers()[1]).toHaveAccessibleDescription(
      "settings.globalProxy.defaultCostMultiplierRequired",
    );

    fireEvent.change(multipliers()[1], { target: { value: "-1" } });
    expect(multipliers()[1]).toHaveAccessibleDescription(
      "settings.globalProxy.defaultCostMultiplierInvalid",
    );
    // even the unmount flush is blocked by the invalid value
    unmount();
    await Promise.resolve();
    expect(proxyApiMock.setDefaultCostMultiplier).not.toHaveBeenCalled();
  });

  it("reports a failed save inline and keeps the edit (UX-08)", async () => {
    proxyApiMock.setDefaultCostMultiplier.mockRejectedValue("disk full");
    renderPanel();
    await waitFor(() => expect(multipliers()).toHaveLength(4));

    fireEvent.change(multipliers()[3], { target: { value: "3" } });

    await waitFor(() =>
      expect(screen.getByRole("status")).toHaveTextContent(
        "common.autoSave.failed",
      ),
    );
    expect((multipliers()[3] as HTMLInputElement).value).toBe("3");
  });

  it("reports a failed config load", async () => {
    proxyApiMock.getPricingModelSource.mockRejectedValue(
      new Error("db locked"),
    );
    renderPanel();
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.globalProxy.pricingLoadFailed",
      ),
    );
  });

  it("shows an error when model pricing cannot be loaded", async () => {
    usageApiMock.getModelPricing.mockRejectedValue(new Error("no table"));
    renderPanel();
    expect(
      await screen.findByText(/usage\.loadPricingError/),
    ).toBeInTheDocument();
  });

  it("shows an empty state and opens the add dialog", async () => {
    usageApiMock.getModelPricing.mockResolvedValue([]);
    renderPanel();
    expect(await screen.findByText("usage.noPricingData")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "common.add" }));
    expect(screen.getByText("new-model")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "close-edit" }));
    expect(screen.queryByText("new-model")).not.toBeInTheDocument();
  });

  it("opens the edit dialog for a model", async () => {
    renderPanel();
    await screen.findByText("claude-sonnet-4");
    fireEvent.click(screen.getByRole("button", { name: "common.edit" }));
    expect(screen.getByText("editing:claude-sonnet-4")).toBeInTheDocument();
  });

  it("deletes a model after confirmation", async () => {
    renderPanel();
    await screen.findByText("claude-sonnet-4");

    fireEvent.click(screen.getByRole("button", { name: "common.delete" }));
    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText("usage.deleteConfirmTitle"),
    ).toBeInTheDocument();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.delete" }),
    );

    await waitFor(() =>
      expect(usageApiMock.deleteModelPricing).toHaveBeenCalledWith(
        "claude-sonnet-4",
      ),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
  });

  it("cancels a delete", async () => {
    renderPanel();
    await screen.findByText("claude-sonnet-4");

    fireEvent.click(screen.getByRole("button", { name: "common.delete" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.cancel" }),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(usageApiMock.deleteModelPricing).not.toHaveBeenCalled();
  });
});
