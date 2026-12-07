import { useRef, type ReactNode } from "react";
import { render, renderHook, act, waitFor } from "@testing-library/react";
import { QueryClientProvider, useQuery } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  proxyStatusQueryOptions,
  useProxyRuntime,
  useProxyStatus,
  useProxyTakeoverStatus,
} from "@/hooks/useProxyStatus";
import type { ProxyStatus } from "@/types/proxy";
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

  it("invalidates the per-app proxy config after toggling takeover", async () => {
    const { wrapper, queryClient } = createWrapper();
    const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");
    const { result } = renderHook(() => useProxyStatus(), { wrapper });

    await act(async () => {
      await result.current.setTakeoverForApp({
        appType: "codex",
        enabled: true,
      });
    });

    expect(invokeMock).toHaveBeenCalledWith("set_proxy_takeover_for_app", {
      appType: "codex",
      enabled: true,
    });
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["appProxyConfig", "codex"],
    });
  });
});

const runningStatus = (overrides: Partial<ProxyStatus> = {}): ProxyStatus => ({
  running: true,
  address: "127.0.0.1",
  port: 15721,
  active_connections: 0,
  total_requests: 10,
  success_requests: 10,
  failed_requests: 0,
  success_rate: 100,
  uptime_seconds: 1,
  current_provider: "P1",
  current_provider_id: "p1",
  last_request_at: null,
  last_error: null,
  failover_count: 0,
  active_targets: [
    { app_type: "claude", provider_id: "p1", provider_name: "P1" },
  ],
  ...overrides,
});

describe("useProxyRuntime", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it("re-renders only when the runtime fields change, not on counter updates", async () => {
    let status = runningStatus();
    invokeMock.mockImplementation((command: string) =>
      command === "get_proxy_status"
        ? Promise.resolve(status)
        : Promise.resolve(null),
    );
    const { queryClient } = createWrapper();
    const renders = { count: 0 };

    function Probe() {
      const renderCount = useRef(0);
      renderCount.current += 1;
      renders.count = renderCount.current;
      const { data } = useProxyRuntime();
      return (
        <span data-testid="probe">
          {data?.running ? "running" : "stopped"}:
          {data?.activeTargets[0]?.provider_id}
        </span>
      );
    }

    // Reads the raw status, so it shows when a refetch has been delivered.
    function Control() {
      const { data } = useQuery(proxyStatusQueryOptions);
      return <span data-testid="control">{data?.uptime_seconds}</span>;
    }

    const view = render(
      <QueryClientProvider client={queryClient}>
        <Probe />
        <Control />
      </QueryClientProvider>,
    );
    const probeText = () => view.getByTestId("probe").textContent;
    const controlText = () => view.getByTestId("control").textContent;
    await waitFor(() => expect(probeText()).toBe("running:p1"));
    await waitFor(() => expect(controlText()).toBe("1"));
    const settledRenders = renders.count;

    status = runningStatus({
      uptime_seconds: 2,
      total_requests: 11,
      success_requests: 11,
      last_request_at: "2026-01-01T00:00:02Z",
    });
    await act(() => queryClient.refetchQueries({ queryKey: ["proxyStatus"] }));
    await waitFor(() => expect(controlText()).toBe("2"));
    expect(renders.count).toBe(settledRenders);

    status = runningStatus({
      uptime_seconds: 3,
      active_targets: [
        { app_type: "claude", provider_id: "p2", provider_name: "P2" },
      ],
    });
    await act(() => queryClient.refetchQueries({ queryKey: ["proxyStatus"] }));
    await waitFor(() => expect(probeText()).toBe("running:p2"));
    expect(renders.count).toBeGreaterThan(settledRenders);

    view.unmount();
    queryClient.clear();
  });
});

describe("useProxyTakeoverStatus", () => {
  it("returns the get_proxy_takeover_status payload", async () => {
    const takeover = {
      claude: true,
      codex: false,
      gemini: false,
      grokbuild: true,
      opencode: false,
      openclaw: false,
      hermes: false,
    };
    invokeMock.mockReset();
    invokeMock.mockImplementation((command: string) =>
      command === "get_proxy_takeover_status"
        ? Promise.resolve(takeover)
        : Promise.resolve(null),
    );
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useProxyTakeoverStatus(), { wrapper });

    await waitFor(() => expect(result.current.data).toEqual(takeover));
    expect(invokeMock).toHaveBeenCalledWith("get_proxy_takeover_status");
  });
});
