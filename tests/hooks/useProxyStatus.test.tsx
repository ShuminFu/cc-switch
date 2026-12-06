import type { ReactNode } from "react";
import { renderHook, act, waitFor } from "@testing-library/react";
import { QueryClientProvider, useQuery } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  proxyStatusQueryOptions,
  useProxyRuntimeSummary,
  useProxyStatus,
  useProxyTakeoverStatusQuery,
} from "@/hooks/useProxyStatus";
import type { ActiveTarget, ProxyStatus } from "@/types/proxy";
import { createTestQueryClient } from "../utils/testQueryClient";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const invokeMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => {
      if (key === "proxy.server.started") {
        return `代理服务已启动 - ${options?.address}:${options?.port}`;
      }

      if (typeof options?.defaultValue === "string") {
        return options.defaultValue;
      }

      return key;
    },
  }),
}));

interface WrapperProps {
  children: ReactNode;
}

function createWrapper() {
  const queryClient = createTestQueryClient();

  const wrapper = ({ children }: WrapperProps) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );

  return { wrapper, queryClient };
}

describe("useProxyStatus", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();

    invokeMock.mockImplementation((command: string) => {
      if (command === "get_proxy_status") {
        return Promise.resolve({
          running: false,
          address: "127.0.0.1",
          port: 15721,
          active_connections: 0,
          total_requests: 0,
          success_requests: 0,
          failed_requests: 0,
          success_rate: 0,
          uptime_seconds: 0,
          current_provider: null,
          current_provider_id: null,
          last_request_at: null,
          last_error: null,
          failover_count: 0,
        });
      }

      if (command === "get_proxy_takeover_status") {
        return Promise.resolve({
          claude: false,
          codex: false,
          gemini: false,
          grokbuild: false,
          opencode: false,
          openclaw: false,
        });
      }

      if (command === "start_proxy_server") {
        return Promise.resolve({
          address: "127.0.0.1",
          port: 15721,
          started_at: "2026-03-10T00:00:00Z",
        });
      }

      return Promise.resolve(null);
    });
  });

  it("shows interpolated address and port after proxy server starts", async () => {
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useProxyStatus(), { wrapper });

    await waitFor(() => {
      expect(result.current.isLoading).toBe(false);
    });

    await act(async () => {
      await result.current.startProxyServer();
    });

    expect(toastSuccessMock).toHaveBeenCalledWith(
      "代理服务已启动 - 127.0.0.1:15721",
      { closeButton: true },
    );
  });
});

function buildStatus(overrides: Partial<ProxyStatus> = {}): ProxyStatus {
  return {
    running: true,
    address: "127.0.0.1",
    port: 15721,
    active_connections: 0,
    total_requests: 0,
    success_requests: 0,
    failed_requests: 0,
    success_rate: 0,
    uptime_seconds: 0,
    current_provider: null,
    current_provider_id: null,
    last_request_at: null,
    last_error: null,
    failover_count: 0,
    active_targets: [],
    ...overrides,
  };
}

const countProxyStatusCalls = () =>
  invokeMock.mock.calls.filter(([command]) => command === "get_proxy_status")
    .length;

describe("useProxyRuntimeSummary", () => {
  const claudeTarget: ActiveTarget = {
    app_type: "claude",
    provider_name: "Claude One",
    provider_id: "claude-1",
  };
  const codexTarget: ActiveTarget = {
    app_type: "codex",
    provider_name: "Codex One",
    provider_id: "codex-1",
  };

  beforeEach(() => {
    invokeMock.mockReset();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("useProxyRuntimeSummary ignores uptime-only changes", async () => {
    let uptime = 0;
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_proxy_status") {
        uptime += 1;
        return Promise.resolve(
          buildStatus({
            uptime_seconds: uptime,
            total_requests: uptime * 10,
            success_requests: uptime * 10,
            active_targets: [claudeTarget, codexTarget],
          }),
        );
      }
      return Promise.resolve(null);
    });

    const { wrapper, queryClient } = createWrapper();
    let renders = 0;
    const { result } = renderHook(
      () => {
        renders += 1;
        return useProxyRuntimeSummary("claude");
      },
      { wrapper },
    );

    await waitFor(() => {
      expect(result.current).toEqual({
        isRunning: true,
        activeProviderId: "claude-1",
      });
    });

    // Control observer on the same key that reads the full status: it must
    // re-render for uptime changes, proving the notifications were delivered.
    const { result: fullStatus } = renderHook(
      () => useQuery(proxyStatusQueryOptions).data,
      { wrapper },
    );
    await waitFor(() => {
      expect(queryClient.isFetching()).toBe(0);
      expect(fullStatus.current?.uptime_seconds).toBe(uptime);
    });

    const rendersAfterLoad = renders;
    const summaryAfterLoad = result.current;
    const uptimeAfterLoad = uptime;

    await act(() => queryClient.refetchQueries({ queryKey: ["proxyStatus"] }));
    await act(() => queryClient.refetchQueries({ queryKey: ["proxyStatus"] }));

    // The underlying status did change (uptime/counters) ...
    await waitFor(() => {
      expect(fullStatus.current?.uptime_seconds).toBe(uptimeAfterLoad + 2);
    });
    // ... but the summary consumer neither re-rendered nor got a new object.
    expect(renders).toBe(rendersAfterLoad);
    expect(result.current).toBe(summaryAfterLoad);
  });

  it("useProxyRuntimeSummary updates when active target changes", async () => {
    let providerId = "claude-1";
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_proxy_status") {
        return Promise.resolve(
          buildStatus({
            active_targets: [
              { ...claudeTarget, provider_id: providerId },
              codexTarget,
            ],
          }),
        );
      }
      return Promise.resolve(null);
    });

    const { wrapper, queryClient } = createWrapper();
    let renders = 0;
    const { result, rerender } = renderHook(
      ({ appId }: { appId: string }) => {
        renders += 1;
        return useProxyRuntimeSummary(appId);
      },
      { wrapper, initialProps: { appId: "claude" } },
    );

    await waitFor(() => {
      expect(result.current.activeProviderId).toBe("claude-1");
    });
    const rendersAfterLoad = renders;

    providerId = "claude-2";
    await act(() => queryClient.refetchQueries({ queryKey: ["proxyStatus"] }));

    await waitFor(() => {
      expect(result.current).toEqual({
        isRunning: true,
        activeProviderId: "claude-2",
      });
    });
    expect(renders).toBeGreaterThan(rendersAfterLoad);

    // Switching the app re-selects from the cached status without refetching.
    const callsBeforeSwitch = countProxyStatusCalls();
    rerender({ appId: "codex" });
    expect(result.current.activeProviderId).toBe("codex-1");
    rerender({ appId: "gemini" });
    expect(result.current).toEqual({
      isRunning: true,
      activeProviderId: undefined,
    });
    expect(countProxyStatusCalls()).toBe(callsBeforeSwitch);
  });

  it("useProxyRuntimeSummary updates when the proxy stops", async () => {
    let running = true;
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_proxy_status") {
        return Promise.resolve(
          buildStatus({
            running,
            active_targets: running ? [claudeTarget] : [],
          }),
        );
      }
      return Promise.resolve(null);
    });

    const { wrapper, queryClient } = createWrapper();
    const { result } = renderHook(() => useProxyRuntimeSummary("claude"), {
      wrapper,
    });

    await waitFor(() => {
      expect(result.current.isRunning).toBe(true);
    });

    running = false;
    await act(() => queryClient.refetchQueries({ queryKey: ["proxyStatus"] }));

    await waitFor(() => {
      expect(result.current).toEqual({
        isRunning: false,
        activeProviderId: undefined,
      });
    });
  });

  it("useProxyRuntimeSummary keeps polling while running", async () => {
    vi.useFakeTimers();
    let uptime = 0;
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_proxy_status") {
        uptime += 1;
        return Promise.resolve(
          buildStatus({
            uptime_seconds: uptime,
            active_targets: [claudeTarget],
          }),
        );
      }
      return Promise.resolve(null);
    });

    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useProxyRuntimeSummary("claude"), {
      wrapper,
    });

    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(result.current.isRunning).toBe(true);
    expect(countProxyStatusCalls()).toBe(1);

    // The summary does not change on uptime-only polls, yet polling continues
    // because the interval is derived from the raw cached status.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(countProxyStatusCalls()).toBe(2);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(countProxyStatusCalls()).toBe(3);
  });

  it("does not poll while the proxy is stopped", async () => {
    vi.useFakeTimers();
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_proxy_status") {
        return Promise.resolve(buildStatus({ running: false }));
      }
      return Promise.resolve(null);
    });

    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useProxyRuntimeSummary("claude"), {
      wrapper,
    });

    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(result.current.isRunning).toBe(false);
    expect(countProxyStatusCalls()).toBe(1);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(6000);
    });
    expect(countProxyStatusCalls()).toBe(1);
  });
});

describe("useProxyTakeoverStatusQuery", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("returns takeover status without polling", async () => {
    vi.useFakeTimers();
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_proxy_takeover_status") {
        return Promise.resolve({
          claude: true,
          codex: false,
          gemini: false,
          grokbuild: false,
          opencode: false,
          openclaw: false,
          hermes: false,
        });
      }
      return Promise.resolve(null);
    });

    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useProxyTakeoverStatusQuery(), {
      wrapper,
    });

    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(result.current?.claude).toBe(true);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(10000);
    });
    expect(
      invokeMock.mock.calls.filter(
        ([command]) => command === "get_proxy_takeover_status",
      ),
    ).toHaveLength(1);
  });
});
