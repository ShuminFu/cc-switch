import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { FailoverPolicySection } from "@/components/proxy/FailoverPolicySection";
import type { FailoverPolicy } from "@/types/generated/FailoverPolicy";
import { createTestQueryClient } from "../utils/testQueryClient";

const failoverApi = vi.hoisted(() => ({
  getFailoverPolicy: vi.fn(),
  setFailoverPolicy: vi.fn(),
}));

vi.mock("@/lib/api/failover", () => ({ failoverApi }));

vi.mock("@/lib/query/failover", () => ({
  useFailoverQueue: () => ({
    data: [
      { providerId: "p1", providerName: "Alpha", sortIndex: 1 },
      { providerId: "p2", providerName: "Beta", sortIndex: 2 },
    ],
  }),
  useAvailableProvidersForFailover: () => ({
    data: [{ id: "spare", name: "Spare", settingsConfig: {} }],
  }),
}));

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

const policy: FailoverPolicy = {
  perProviderRetries: 0,
  retryBackoffMs: 500,
  failbackMode: "afterDwell",
  dwellSeconds: 300,
  balancing: "ordered",
  weights: {},
  stickySessions: false,
  stickyTtlSeconds: 3600,
  maxConcurrency: {},
  queueTimeoutMs: 30000,
  emergencyProviderId: null,
};

function renderSection() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <FailoverPolicySection appType="claude" />
    </QueryClientProvider>,
  );
}

describe("FailoverPolicySection", () => {
  beforeEach(() => {
    failoverApi.getFailoverPolicy.mockReset();
    failoverApi.setFailoverPolicy.mockReset();
    failoverApi.getFailoverPolicy.mockResolvedValue(policy);
    failoverApi.setFailoverPolicy.mockImplementation(
      async (_app: string, p: FailoverPolicy) => p,
    );
  });

  it("saves sticky sessions and per-provider concurrency limits", async () => {
    renderSection();
    const sticky = await screen.findByRole("switch", {
      name: "failoverPolicy.stickySessions",
    });
    await userEvent.click(sticky);

    fireEvent.change(
      screen.getByLabelText("failoverPolicy.maxConcurrency Alpha"),
      { target: { value: "2" } },
    );
    // Weights only apply to the weighted strategy.
    expect(screen.getByLabelText("failoverPolicy.weight Alpha")).toBeDisabled();

    await userEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(failoverApi.setFailoverPolicy).toHaveBeenCalledTimes(1),
    );
    const [app, saved] = failoverApi.setFailoverPolicy.mock.calls[0];
    expect(app).toBe("claude");
    expect(saved.stickySessions).toBe(true);
    expect(saved.maxConcurrency).toEqual({ p1: 2 });
  });

  it("clears a concurrency limit set back to 0", async () => {
    failoverApi.getFailoverPolicy.mockResolvedValue({
      ...policy,
      maxConcurrency: { p1: 3 },
    });
    renderSection();
    const input = await screen.findByLabelText(
      "failoverPolicy.maxConcurrency Alpha",
    );
    await waitFor(() => expect(input).toHaveValue(3));
    fireEvent.change(input, { target: { value: "0" } });
    await userEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(failoverApi.setFailoverPolicy).toHaveBeenCalledTimes(1),
    );
    expect(
      failoverApi.setFailoverPolicy.mock.calls[0][1].maxConcurrency,
    ).toEqual({});
  });
});
