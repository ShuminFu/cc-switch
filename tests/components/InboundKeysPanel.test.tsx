import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi, beforeEach } from "vitest";
import type { InboundKeyView } from "@/types/proxy";

const api = vi.hoisted(() => ({
  list: vi.fn(),
  create: vi.fn(),
  update: vi.fn(),
  remove: vi.fn(),
  rotate: vi.fn(),
  rotateGatewayToken: vi.fn(),
}));
vi.mock("@/lib/api/inboundKeys", () => ({ inboundKeysApi: api }));

import InboundKeysPanel, {
  parseBudget,
  parseExpiry,
  parseLimit,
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
    rpm: 2,
    tpm: null,
    maxConcurrency: null,
    expiresAt: null,
    allowedApps: ["codex"],
    lastUsedAt: null,
    previousValidUntil: null,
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
    fireEvent.change(screen.getByLabelText("proxy.inboundKeys.rpm"), {
      target: { value: "0" },
    });
    expect(create).toBeDisabled();
    fireEvent.change(screen.getByLabelText("proxy.inboundKeys.rpm"), {
      target: { value: "2" },
    });
    fireEvent.click(screen.getByRole("button", { name: "codex" }));
    fireEvent.click(create);
    await waitFor(() =>
      expect(api.create).toHaveBeenCalledWith(
        {
          name: "CI runner",
          dailyBudgetUsd: 2.5,
          monthlyBudgetUsd: undefined,
          allowedModels: ["fast-*", "cheap-model"],
          rpm: 2,
          tpm: undefined,
          maxConcurrency: undefined,
          expiresAt: undefined,
          allowedApps: ["codex"],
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
        // CCS-1308: toggling keeps the key's limits and scope.
        expect.objectContaining({
          name: "Laptop",
          enabled: false,
          rpm: 2,
          allowedApps: ["codex"],
        }),
      ),
    );
  });

  it("rotates a key with a grace period and shows the new secret", async () => {
    api.rotate.mockResolvedValue({ key: view.key, secret: "ccsk-rotated" });
    renderPanel();
    fireEvent.click(
      await screen.findByRole("button", { name: "proxy.inboundKeys.rotate" }),
    );
    fireEvent.click(
      await screen.findByRole("button", {
        name: "proxy.inboundKeys.rotateConfirm",
      }),
    );
    await waitFor(() => expect(api.rotate).toHaveBeenCalledWith("k1", 60));
    expect(await screen.findByText("ccsk-rotated")).toBeInTheDocument();
  });

  it("rotates the Claude Desktop gateway token (CCS-910)", async () => {
    api.rotateGatewayToken.mockResolvedValue(true);
    renderPanel();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "proxy.inboundKeys.gatewayRotate",
      }),
    );
    const buttons = await screen.findAllByRole("button", {
      name: "proxy.inboundKeys.gatewayRotate",
    });
    fireEvent.click(buttons[buttons.length - 1]);
    await waitFor(() => expect(api.rotateGatewayToken).toHaveBeenCalled());
  });

  it("parses limits and expiry dates", () => {
    expect(parseLimit("")).toBeUndefined();
    expect(parseLimit("5")).toBe(5);
    expect(parseLimit("1.5")).toBeNull();
    expect(parseLimit("0")).toBeNull();
    expect(parseExpiry("")).toBeUndefined();
    const at = parseExpiry("2030-01-02");
    expect(at).toBe(
      Math.floor(new Date("2030-01-02T23:59:59").getTime() / 1000),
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
