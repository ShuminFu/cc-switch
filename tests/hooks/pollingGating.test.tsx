/**
 * CCS-809 / CCS-527: polling is gated. Nothing polls while the proxy is off,
 * and the event-driven queries' fallback poll stops while the window is in
 * the background.
 */
import { act, render } from "@testing-library/react";
import {
  QueryClient,
  QueryClientProvider,
  focusManager,
} from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  getAllProviderHealth: vi.fn(),
  getProxyStatus: vi.fn(),
  getProxyTakeoverStatus: vi.fn(),
  getAllProviders: vi.fn(),
  getCurrentProvider: vi.fn(),
}));

vi.mock("@/lib/api/failover", () => ({
  failoverApi: {
    getAllProviderHealth: (...a: unknown[]) => api.getAllProviderHealth(...a),
  },
}));
vi.mock("@/lib/api/proxy", () => ({
  proxyApi: {
    getProxyStatus: (...a: unknown[]) => api.getProxyStatus(...a),
    getProxyTakeoverStatus: (...a: unknown[]) =>
      api.getProxyTakeoverStatus(...a),
  },
}));
vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return {
    ...actual,
    providersApi: {
      ...actual.providersApi,
      getAll: (...a: unknown[]) => api.getAllProviders(...a),
      getCurrent: (...a: unknown[]) => api.getCurrentProvider(...a),
    },
  };
});

import {
  HEALTH_FALLBACK_POLL_MS,
  useAllProviderHealth,
} from "@/lib/query/failover";
import { useProvidersQuery } from "@/lib/query/queries";
import { useProxyStatus } from "@/hooks/useProxyStatus";

let client: QueryClient;

function mount(ui: React.ReactElement) {
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
}

async function advance(ms: number) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

beforeEach(() => {
  vi.useFakeTimers();
  focusManager.setFocused(true);
  client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  api.getProxyTakeoverStatus.mockResolvedValue({});
  api.getAllProviders.mockResolvedValue({});
  api.getCurrentProvider.mockResolvedValue("");
  api.getAllProviderHealth.mockResolvedValue([]);
});

afterEach(() => {
  client.clear();
  focusManager.setFocused(undefined);
  vi.useRealTimers();
  vi.clearAllMocks();
});

describe("polling gating (CCS-809)", () => {
  it("does not poll the proxy status while the proxy is stopped", async () => {
    api.getProxyStatus.mockResolvedValue({ running: false });
    function Probe() {
      useProxyStatus();
      return null;
    }
    mount(<Probe />);
    await advance(0);
    expect(api.getProxyStatus).toHaveBeenCalledTimes(1);

    await advance(5 * 60_000);
    expect(api.getProxyStatus).toHaveBeenCalledTimes(1);
  });

  it("polls the proxy status while running and stops once it reports stopped", async () => {
    api.getProxyStatus.mockResolvedValue({ running: true });
    function Probe() {
      useProxyStatus();
      return null;
    }
    mount(<Probe />);
    await advance(0);
    await advance(10_000);
    const whileRunning = api.getProxyStatus.mock.calls.length;
    expect(whileRunning).toBeGreaterThan(1);

    api.getProxyStatus.mockResolvedValue({ running: false });
    await advance(5_000);
    const afterStop = api.getProxyStatus.mock.calls.length;
    await advance(5 * 60_000);
    expect(api.getProxyStatus.mock.calls.length).toBe(afterStop);
  });

  it("refreshes the provider list only while the proxy is running", async () => {
    function Probe({ running }: { running: boolean }) {
      useProvidersQuery("claude", { isProxyRunning: running });
      return null;
    }
    const view = mount(<Probe running={false} />);
    await advance(0);
    const initial = api.getAllProviders.mock.calls.length;
    expect(initial).toBeGreaterThan(0);
    await advance(5 * 60_000);
    expect(api.getAllProviders.mock.calls.length).toBe(initial);

    view.rerender(
      <QueryClientProvider client={client}>
        <Probe running={true} />
      </QueryClientProvider>,
    );
    await advance(60_000);
    expect(api.getAllProviders.mock.calls.length).toBeGreaterThan(initial);
  });

  it("pauses the health fallback poll while the window is in the background", async () => {
    function Probe() {
      useAllProviderHealth("claude");
      return null;
    }
    mount(<Probe />);
    await advance(0);
    expect(api.getAllProviderHealth).toHaveBeenCalledTimes(1);

    act(() => focusManager.setFocused(false));
    await advance(10 * HEALTH_FALLBACK_POLL_MS);
    expect(api.getAllProviderHealth).toHaveBeenCalledTimes(1);

    act(() => focusManager.setFocused(true));
    await advance(HEALTH_FALLBACK_POLL_MS + 1_000);
    expect(api.getAllProviderHealth.mock.calls.length).toBeGreaterThan(1);
  });
});
