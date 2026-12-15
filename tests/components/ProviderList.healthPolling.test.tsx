import { act, render } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  vi,
  type MockInstance,
} from "vitest";
import { ProviderList } from "@/components/providers/ProviderList";
import { failoverApi } from "@/lib/api/failover";
import type { Provider } from "@/types";
import type { ProviderHealth } from "@/types/proxy";
import { createTestQueryClient } from "../utils/testQueryClient";

/**
 * CCS-292: provider cards poll get_provider_health only while their circuit
 * badge can show, i.e. the proxy runs and the provider is in the failover
 * queue.
 */

let failoverQueue: Array<{ providerId: string }> = [];

vi.mock("@/lib/query/failover", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/query/failover")>()),
  useAutoFailoverEnabled: () => ({ data: true }),
  useFailoverQueue: () => ({ data: failoverQueue }),
}));

const providers: Record<string, Provider> = Object.fromEntries(
  ["p1", "p2", "p3", "p4"].map((id, index) => [
    id,
    {
      id,
      name: `Provider ${id}`,
      settingsConfig: {},
      category: "custom",
      sortIndex: index,
    } satisfies Provider,
  ]),
);

const healthy: ProviderHealth = {
  provider_id: "p1",
  app_type: "claude",
  is_healthy: true,
  consecutive_failures: 0,
  last_success_at: null,
  last_failure_at: null,
  last_error: null,
  updated_at: "2026-01-01T00:00:00Z",
};

let healthCalls: MockInstance<typeof failoverApi.getProviderHealth>;

beforeEach(() => {
  vi.useFakeTimers();
  failoverQueue = [];
  healthCalls = vi
    .spyOn(failoverApi, "getProviderHealth")
    .mockResolvedValue(healthy);
});

afterEach(() => {
  vi.useRealTimers();
});

const renderList = (proxy: { running: boolean; takeover: boolean }) =>
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <ProviderList
        providers={providers}
        currentProviderId="p1"
        appId="claude"
        onSwitch={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
        isProxyRunning={proxy.running}
        isProxyTakeover={proxy.takeover}
      />
    </QueryClientProvider>,
  );

const waitTenSeconds = () =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(10_000);
  });

describe("ProviderList health polling (CCS-292)", () => {
  it("makes no health calls over 10 s while the proxy is stopped", async () => {
    // Takeover and the queue would let p1 and p2 poll; only the stopped
    // proxy holds them back.
    failoverQueue = [{ providerId: "p1" }, { providerId: "p2" }];
    renderList({ running: false, takeover: true });

    await waitTenSeconds();

    expect(healthCalls).not.toHaveBeenCalled();
  });

  it("polls only the queued providers while the proxy runs", async () => {
    failoverQueue = [{ providerId: "p2" }];
    renderList({ running: true, takeover: true });

    await waitTenSeconds();

    const polled = new Set(healthCalls.mock.calls.map(([id]) => id));
    expect(polled).toEqual(new Set(["p2"]));
    // The first load, then every 5 s.
    expect(healthCalls).toHaveBeenCalledTimes(3);
  });
});
