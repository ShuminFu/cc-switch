import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { FailoverQueueManager } from "@/components/proxy/FailoverQueueManager";
import type { FailoverQueueItem, ProviderHealth } from "@/types/proxy";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}));

const TAURI = "http://tauri.local";
const RESET_LABEL = "proxy.failoverQueue.resetBreaker";

const QUEUE: FailoverQueueItem[] = [
  { providerId: "p1", providerName: "P1", sortIndex: 0 },
];

const health = (overrides: Partial<ProviderHealth> = {}): ProviderHealth => ({
  provider_id: "p1",
  app_type: "claude",
  is_healthy: true,
  consecutive_failures: 0,
  last_success_at: null,
  last_failure_at: null,
  last_error: null,
  updated_at: "2026-01-01T00:00:00Z",
  ...overrides,
});

interface Backend {
  healthCalls: number;
  statsCalls: number;
  resetBodies: unknown[];
}

const installBackend = (
  healthRecord: ProviderHealth,
  resetResponse: () => Response = () => HttpResponse.json(null),
): Backend => {
  const backend: Backend = { healthCalls: 0, statsCalls: 0, resetBodies: [] };
  server.use(
    http.post(`${TAURI}/get_failover_queue`, () => HttpResponse.json(QUEUE)),
    http.post(`${TAURI}/get_available_providers_for_failover`, () =>
      HttpResponse.json([]),
    ),
    http.post(`${TAURI}/get_auto_failover_enabled`, () =>
      HttpResponse.json(false),
    ),
    http.post(`${TAURI}/get_provider_health`, () => {
      backend.healthCalls += 1;
      return HttpResponse.json(healthRecord);
    }),
    http.post(`${TAURI}/get_circuit_breaker_stats`, () => {
      backend.statsCalls += 1;
      return HttpResponse.json(null);
    }),
    http.post(`${TAURI}/reset_circuit_breaker`, async ({ request }) => {
      backend.resetBodies.push(await request.json());
      return resetResponse();
    }),
  );
  return backend;
};

const renderManager = (disabled: boolean) => {
  const queryClient = createTestQueryClient();
  return render(
    <QueryClientProvider client={queryClient}>
      <FailoverQueueManager appType="claude" disabled={disabled} />
    </QueryClientProvider>,
  );
};

describe("FailoverQueueManager circuit breaker controls", () => {
  beforeEach(() => {
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
  });

  it("resets an unhealthy provider's breaker and refetches its health", async () => {
    const backend = installBackend(
      health({ is_healthy: false, consecutive_failures: 5 }),
    );
    renderManager(false);

    const resetButton = await screen.findByRole("button", {
      name: RESET_LABEL,
    });
    const healthCallsBefore = backend.healthCalls;
    await userEvent.click(resetButton);

    await waitFor(() =>
      expect(backend.resetBodies).toEqual([
        { providerId: "p1", appType: "claude" },
      ]),
    );
    await waitFor(() =>
      expect(backend.healthCalls).toBeGreaterThan(healthCallsBefore),
    );
    await waitFor(() => expect(toast.success).toHaveBeenCalledTimes(1));
    expect(String(vi.mocked(toast.success).mock.calls[0][0])).toContain("P1");
    expect(toast.error).not.toHaveBeenCalled();
  });

  it("shows no reset button for a healthy provider without a breaker", async () => {
    const backend = installBackend(health());
    renderManager(false);

    await screen.findByText("P1");
    await waitFor(() => expect(backend.healthCalls).toBeGreaterThan(0));
    await waitFor(() => expect(backend.statsCalls).toBeGreaterThan(0));

    expect(screen.queryByRole("button", { name: RESET_LABEL })).toBeNull();
  });

  it("does not poll health or breaker stats while disabled", async () => {
    const backend = installBackend(
      health({ is_healthy: false, consecutive_failures: 5 }),
    );
    renderManager(true);

    await screen.findByText("P1");
    await new Promise((resolve) => setTimeout(resolve, 50));

    expect(backend.healthCalls).toBe(0);
    expect(backend.statsCalls).toBe(0);
    expect(screen.queryByRole("button", { name: RESET_LABEL })).toBeNull();
  });

  it("shows the backend reason when the reset fails", async () => {
    installBackend(
      health({ is_healthy: false, consecutive_failures: 5 }),
      () => new HttpResponse("breaker store locked", { status: 500 }),
    );
    renderManager(false);

    await userEvent.click(
      await screen.findByRole("button", { name: RESET_LABEL }),
    );

    await waitFor(() => expect(toast.error).toHaveBeenCalledTimes(1));
    expect(String(vi.mocked(toast.error).mock.calls[0][0])).toContain(
      "breaker store locked",
    );
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("gives the icon-only add button an accessible name", async () => {
    installBackend(health());
    renderManager(false);

    await screen.findByText("P1");
    expect(screen.getByRole("button", { name: "添加" })).toBeInTheDocument();
  });
});
