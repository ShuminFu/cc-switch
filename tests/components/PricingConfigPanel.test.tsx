import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { PricingConfigPanel } from "@/components/usage/PricingConfigPanel";
import { createTestQueryClient } from "../utils/testQueryClient";
import { mockCommand } from "../utils/mockCommand";

const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("@/lib/toast", () => ({ toast: toastMock }));

// Stable `t`: the panel reloads its defaults whenever `t` changes.
const i18nMock = vi.hoisted(() => {
  const value = { t: (key: string) => key, i18n: { language: "en" } };
  return { useTranslation: () => value };
});
vi.mock("react-i18next", () => i18nMock);

vi.mock("@/components/usage/PricingEditModal", () => ({
  PricingEditModal: ({
    model,
    isNew,
  }: {
    model: { modelId: string };
    isNew: boolean;
  }) => <div data-testid="pricing-edit">{isNew ? "new" : model.modelId}</div>,
}));

const pricing = [
  {
    modelId: "claude-sonnet",
    displayName: "Sonnet",
    inputCostPerMillion: "3",
    outputCostPerMillion: "15",
    cacheReadCostPerMillion: "0.3",
    cacheCreationCostPerMillion: "3.75",
  },
];

function renderPanel() {
  const client = createTestQueryClient();
  render(
    <QueryClientProvider client={client}>
      <PricingConfigPanel />
    </QueryClientProvider>,
  );
}

function mockDefaults() {
  mockCommand("get_model_pricing", pricing);
  mockCommand("get_default_cost_multiplier", ({ appType }) =>
    appType === "codex" ? "1.5" : "1",
  );
  mockCommand("get_pricing_model_source", ({ appType }) =>
    appType === "gemini" ? "request" : "response",
  );
}

describe("PricingConfigPanel", () => {
  it("lists model prices and per-app defaults", async () => {
    mockDefaults();
    renderPanel();
    expect(await screen.findByText("claude-sonnet")).toBeInTheDocument();
    expect(screen.getByText("Sonnet")).toBeInTheDocument();
    expect(screen.getByText("$15")).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.getByDisplayValue("1.5")).toBeInTheDocument(),
    );
    // Save is disabled until something changes.
    expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
  });

  it("validates and saves edited multipliers", async () => {
    mockDefaults();
    const setMultiplier = mockCommand("set_default_cost_multiplier", null);
    const setSource = mockCommand("set_pricing_model_source", null);
    renderPanel();
    const input = await screen.findByDisplayValue("1.5");

    fireEvent.change(input, { target: { value: "" } });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    expect(toastMock.error).toHaveBeenCalledWith(
      "apps.codex: settings.globalProxy.defaultCostMultiplierRequired",
    );

    fireEvent.change(input, { target: { value: "-2" } });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    expect(toastMock.error).toHaveBeenCalledWith(
      "apps.codex: settings.globalProxy.defaultCostMultiplierInvalid",
    );

    fireEvent.change(input, { target: { value: "2" } });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "settings.globalProxy.pricingSaved",
      ),
    );
    expect(setMultiplier).toContainEqual({ appType: "codex", value: "2" });
    expect(setSource).toContainEqual({ appType: "gemini", value: "request" });
  });

  it("reports a failed save", async () => {
    mockDefaults();
    mockCommand("set_default_cost_multiplier", new Error("disk full"));
    mockCommand("set_pricing_model_source", null);
    renderPanel();
    fireEvent.change(await screen.findByDisplayValue("1.5"), {
      target: { value: "3" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.globalProxy.pricingSaveFailed",
      ),
    );
  });

  it("reports failed defaults loading", async () => {
    mockCommand("get_model_pricing", []);
    mockCommand("get_default_cost_multiplier", new Error("boom"));
    renderPanel();
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.globalProxy.pricingLoadFailed",
      ),
    );
    expect(screen.getByText("usage.noPricingData")).toBeInTheDocument();
  });

  it("opens the editor for new and existing models", async () => {
    mockDefaults();
    renderPanel();
    await screen.findByText("claude-sonnet");
    fireEvent.click(screen.getByRole("button", { name: "common.add" }));
    expect(screen.getByTestId("pricing-edit")).toHaveTextContent("new");
    fireEvent.click(screen.getByRole("button", { name: "common.edit" }));
    expect(screen.getByTestId("pricing-edit")).toHaveTextContent(
      "claude-sonnet",
    );
  });

  it("deletes a model after confirmation", async () => {
    mockDefaults();
    const deleted = mockCommand("delete_model_pricing", null);
    renderPanel();
    await screen.findByText("claude-sonnet");
    fireEvent.click(screen.getByRole("button", { name: "common.delete" }));
    expect(screen.getByText("usage.deleteConfirmTitle")).toBeInTheDocument();
    const buttons = screen.getAllByRole("button", { name: "common.delete" });
    fireEvent.click(buttons[buttons.length - 1]);
    await waitFor(() =>
      expect(deleted).toEqual([{ modelId: "claude-sonnet" }]),
    );
  });

  it("shows a load error", async () => {
    mockCommand("get_model_pricing", new Error("db locked"));
    renderPanel();
    expect(
      await screen.findByText(/usage.loadPricingError/),
    ).toBeInTheDocument();
  });
});
