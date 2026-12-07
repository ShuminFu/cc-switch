import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import type { ReactElement } from "react";
import { describe, expect, it, vi } from "vitest";
import { PricingConfigPanel } from "@/components/usage/PricingConfigPanel";
import { UnpricedModelsSection } from "@/components/usage/UnpricedModelsSection";
import type { ModelPricing, UnpricedModel } from "@/types/usage";
import { server } from "../msw/server";

const TAURI_ENDPOINT = "http://tauri.local";

const editModalProps = vi.hoisted(() =>
  vi.fn<(props: { model: ModelPricing; isNew: boolean }) => void>(),
);

vi.mock("@/components/usage/PricingEditModal", () => ({
  PricingEditModal: (props: { model: ModelPricing; isNew: boolean }) => {
    editModalProps(props);
    return <div data-testid="pricing-edit-modal" />;
  },
}));

const UNPRICED: UnpricedModel[] = [
  {
    model: "acme/Custom-Model:beta",
    pricingId: "custom-model",
    appTypes: ["claude", "codex"],
    requestCount: 1234,
    totalTokens: 2_500_000,
    lastSeen: 1_760_000_000,
  },
  {
    model: "other-model",
    pricingId: "other-model",
    appTypes: ["gemini"],
    requestCount: 3,
    totalTokens: 900,
    lastSeen: 1_750_000_000,
  },
];

function serveUnpriced(models: UnpricedModel[]) {
  const requests = vi.fn();
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_unpriced_models`, () => {
      requests();
      return HttpResponse.json(models);
    }),
  );
  return requests;
}

function renderWithClient(ui: ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
}

describe("UnpricedModelsSection", () => {
  it("lists models used without pricing", async () => {
    serveUnpriced(UNPRICED);
    renderWithClient(<UnpricedModelsSection onAddPrice={vi.fn()} />);

    expect(
      await screen.findByText("acme/Custom-Model:beta"),
    ).toBeInTheDocument();
    // The normalized id the price will be saved under is shown when it differs.
    expect(screen.getByText("custom-model")).toBeInTheDocument();
    expect(screen.getByText("other-model")).toBeInTheDocument();
    expect(screen.getByText("usage.unpricedModels.title")).toBeInTheDocument();
    expect(screen.getByText("claude, codex")).toBeInTheDocument();
    expect(screen.getByText("1,234")).toBeInTheDocument();
    // Test i18n runs in zh, which uses 万/亿 units.
    expect(screen.getByText("250.0 万")).toBeInTheDocument();
    expect(
      screen.getAllByRole("button", { name: /usage.unpricedModels.addPrice/ }),
    ).toHaveLength(2);
  });

  it("renders nothing when every used model has a price", async () => {
    const requests = serveUnpriced([]);
    const { container } = renderWithClient(
      <UnpricedModelsSection onAddPrice={vi.fn()} />,
    );

    await waitFor(() => expect(requests).toHaveBeenCalled());
    await waitFor(() => expect(container).toBeEmptyDOMElement());
  });

  it("passes the pricing id and model name to the add handler", async () => {
    serveUnpriced(UNPRICED);
    const onAddPrice = vi.fn();
    renderWithClient(<UnpricedModelsSection onAddPrice={onAddPrice} />);

    const buttons = await screen.findAllByRole("button", {
      name: /usage.unpricedModels.addPrice/,
    });
    fireEvent.click(buttons[0]);

    expect(onAddPrice).toHaveBeenCalledWith({
      modelId: "custom-model",
      displayName: "acme/Custom-Model:beta",
    });
  });

  it("opens the add-pricing modal prefilled from the pricing panel", async () => {
    serveUnpriced(UNPRICED);
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_model_pricing`, () =>
        HttpResponse.json([]),
      ),
      http.post(`${TAURI_ENDPOINT}/get_default_cost_multiplier`, () =>
        HttpResponse.json("1"),
      ),
      http.post(`${TAURI_ENDPOINT}/get_pricing_model_source`, () =>
        HttpResponse.json("response"),
      ),
    );
    renderWithClient(<PricingConfigPanel />);

    const buttons = await screen.findAllByRole("button", {
      name: /usage.unpricedModels.addPrice/,
    });
    fireEvent.click(buttons[1]);

    expect(await screen.findByTestId("pricing-edit-modal")).toBeInTheDocument();
    expect(editModalProps).toHaveBeenLastCalledWith(
      expect.objectContaining({
        isNew: true,
        model: {
          modelId: "other-model",
          displayName: "other-model",
          inputCostPerMillion: "0",
          outputCostPerMillion: "0",
          cacheReadCostPerMillion: "0",
          cacheCreationCostPerMillion: "0",
        },
      }),
    );
  });
});
