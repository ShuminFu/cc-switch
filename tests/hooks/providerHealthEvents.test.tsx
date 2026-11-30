import { act, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { emitTauriEvent } from "../msw/tauriMocks";

const api = vi.hoisted(() => ({
  getAllProviderHealth: vi.fn(),
  getProviderHealth: vi.fn(),
  getProxyStatus: vi.fn(),
}));

vi.mock("@/lib/api/failover", () => ({
  failoverApi: {
    getAllProviderHealth: (...a: unknown[]) => api.getAllProviderHealth(...a),
    getProviderHealth: (...a: unknown[]) => api.getProviderHealth(...a),
  },
}));
vi.mock("@/lib/api/proxy", () => ({
  proxyApi: {
    getProxyStatus: (...a: unknown[]) => api.getProxyStatus(...a),
  },
}));

import { useProviderHealth } from "@/lib/query/failover";
import { useProxyEvents } from "@/hooks/useProxyEvents";
import { queryKeys } from "@/lib/query/keys";

const PROVIDERS = Array.from({ length: 30 }, (_, i) => `p${i}`);

function Card({ id }: { id: string }) {
  const { data } = useProviderHealth(id, "claude");
  return (
    <div data-testid={`health-${id}`}>
      {data ? (data.is_healthy ? "healthy" : "unhealthy") : "none"}
    </div>
  );
}

function Tray() {
  useProxyEvents();
  return (
    <>
      {PROVIDERS.map((id) => (
        <Card key={id} id={id} />
      ))}
    </>
  );
}

function health(id: string, isHealthy: boolean) {
  return {
    provider_id: id,
    app_type: "claude",
    is_healthy: isHealthy,
    consecutive_failures: isHealthy ? 0 : 5,
    last_success_at: null,
    last_failure_at: null,
    last_error: null,
    updated_at: "2026-01-01T00:00:00Z",
  };
}

async function flush() {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(0);
  });
}

describe("provider health is event-driven (CCS-527)", () => {
  let client: QueryClient;

  beforeEach(() => {
    vi.useFakeTimers();
    api.getAllProviderHealth.mockReset();
    api.getProviderHealth.mockReset();
    api.getProxyStatus.mockReset();
    client = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: 10_000 } },
    });
  });

  afterEach(() => {
    client.clear();
    vi.useRealTimers();
  });

  it("makes zero health IPC calls while the proxy is off", async () => {
    client.setQueryData(queryKeys.proxy.status, { running: false });
    render(
      <QueryClientProvider client={client}>
        <Tray />
      </QueryClientProvider>,
    );
    await flush();

    await act(async () => {
      await vi.advanceTimersByTimeAsync(5 * 60_000);
    });

    expect(api.getAllProviderHealth).not.toHaveBeenCalled();
    expect(api.getProviderHealth).not.toHaveBeenCalled();
    // The cache-only proxy-status observer never fetches either.
    expect(api.getProxyStatus).not.toHaveBeenCalled();
  });

  it("batches into one call while running and shows an event-driven change within 500 ms", async () => {
    client.setQueryData(queryKeys.proxy.status, { running: true });
    api.getAllProviderHealth.mockResolvedValue(
      PROVIDERS.map((id) => health(id, true)),
    );
    render(
      <QueryClientProvider client={client}>
        <Tray />
      </QueryClientProvider>,
    );
    await flush();

    // 30 cards → one batched IPC call, not 30.
    expect(api.getAllProviderHealth).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId("health-p3")).toHaveTextContent("healthy");

    // No 5 s polling: nothing happens until the 30 s fallback.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(20_000);
    });
    expect(api.getAllProviderHealth).toHaveBeenCalledTimes(1);

    api.getAllProviderHealth.mockResolvedValue(
      PROVIDERS.map((id) => health(id, id !== "p3")),
    );
    await act(async () => {
      emitTauriEvent("provider-health-changed", {
        appType: "claude",
        providerId: "p3",
      });
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(500);
    });

    expect(api.getAllProviderHealth).toHaveBeenCalledTimes(2);
    expect(screen.getByTestId("health-p3")).toHaveTextContent("unhealthy");
  });

  it("stops health IPC once a proxy-state-changed event reports the proxy off", async () => {
    client.setQueryData(queryKeys.proxy.status, { running: true });
    api.getAllProviderHealth.mockResolvedValue([]);
    api.getProxyStatus.mockResolvedValue({ running: false });
    render(
      <QueryClientProvider client={client}>
        <Tray />
      </QueryClientProvider>,
    );
    await flush();
    expect(api.getAllProviderHealth).toHaveBeenCalledTimes(1);

    // Simulate App's useProxyStatus refetching the status after the event.
    await act(async () => {
      emitTauriEvent("proxy-state-changed", { running: false });
      client.setQueryData(queryKeys.proxy.status, { running: false });
    });
    await flush();
    const callsAfterStop = api.getAllProviderHealth.mock.calls.length;

    await act(async () => {
      await vi.advanceTimersByTimeAsync(5 * 60_000);
    });
    expect(api.getAllProviderHealth.mock.calls.length).toBe(callsAfterStop);
  });
});
