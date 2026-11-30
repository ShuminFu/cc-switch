import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi, beforeEach } from "vitest";
import type { InboundKeyView } from "@/types/proxy";

const api = vi.hoisted(() => ({
  list: vi.fn(),
  create: vi.fn(),
  update: vi.fn(),
  remove: vi.fn(),
}));
vi.mock("@/lib/api/inboundKeys", () => ({ inboundKeysApi: api }));

import InboundKeysPanel, {
  parseBudget,
  parseModels,
} from "@/components/proxy/InboundKeysPanel";

const view: InboundKeyView = {
  key: {
    id: "k1",
    name: "Laptop",
    keyPrefix: "ccsk-1234567",
    enabled: true,
    dailyBudgetUsd: 5,
    monthlyBudgetUsd: null,
    allowedModels: ["fast-*"],
    createdAt: 1,
  },
  usage: {
    requestsToday: 3,
    costTodayUsd: 0.25,
    requestsMonth: 10,
    costMonthUsd: 1.5,
    lastUsedAt: 2,
  },
};

const renderPanel = () =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <InboundKeysPanel />
    </QueryClientProvider>,
  );

describe("inbound API keys panel (CCS-711)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    api.list.mockResolvedValue([view]);
  });

  it("lists keys with their per-key usage", async () => {
    renderPanel();
    expect(await screen.findByText("ccsk-1234567…")).toBeInTheDocument();
    expect(screen.getByText("proxy.inboundKeys.usageLine")).toBeInTheDocument();
    expect(
      screen.getByRole("switch", { name: "proxy.inboundKeys.enabled" }),
    ).toHaveAttribute("aria-checked", "true");
  });

  it("creates a key and shows its secret once", async () => {
    api.create.mockResolvedValue({
      key: { ...view.key, id: "k2" },
      secret: "ccsk-secret-value",
    });
    renderPanel();
    const create = screen.getByRole("button", {
      name: "proxy.inboundKeys.create",
    });
    expect(create).toBeDisabled();
    fireEvent.change(screen.getByLabelText("proxy.inboundKeys.name"), {
      target: { value: " CI runner " },
    });
    fireEvent.change(screen.getByLabelText("proxy.inboundKeys.models"), {
      target: { value: "fast-*, cheap-model" },
    });
    fireEvent.change(screen.getByLabelText("proxy.inboundKeys.dailyBudget"), {
      target: { value: "-1" },
    });
    expect(create).toBeDisabled();
    fireEvent.change(screen.getByLabelText("proxy.inboundKeys.dailyBudget"), {
      target: { value: "2.5" },
    });
    fireEvent.click(create);
    await waitFor(() =>
      expect(api.create).toHaveBeenCalledWith(
        {
          name: "CI runner",
          dailyBudgetUsd: 2.5,
          monthlyBudgetUsd: undefined,
          allowedModels: ["fast-*", "cheap-model"],
        },
        expect.anything(),
      ),
    );
    expect(await screen.findByText("ccsk-secret-value")).toBeInTheDocument();
  });

  it("disables a key", async () => {
    api.update.mockResolvedValue(view);
    renderPanel();
    fireEvent.click(
      await screen.findByRole("switch", { name: "proxy.inboundKeys.enabled" }),
    );
    await waitFor(() =>
      expect(api.update).toHaveBeenCalledWith(
        "k1",
        expect.objectContaining({ name: "Laptop", enabled: false }),
      ),
    );
  });

  it("parses budgets and model lists", () => {
    expect(parseBudget("")).toBeUndefined();
    expect(parseBudget("3")).toBe(3);
    expect(parseBudget("0")).toBeNull();
    expect(parseBudget("abc")).toBeNull();
    expect(parseModels("a, b\nc,,")).toEqual(["a", "b", "c"]);
  });
});
