import type { ReactNode } from "react";
import { renderHook, act, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { proxyKeys } from "@/lib/query/proxy";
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

    invokeMock.mockImplementation(function respond(
      command: string,
    ): Promise<unknown> {
      if (command === "get_proxy_overview") {
        return Promise.all([
          respond("get_proxy_status"),
          respond("get_proxy_takeover_status"),
        ]).then(([status, takeover]) => ({ status, takeover }));
      }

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

  it("keeps the established proxy query key shapes", () => {
    expect(proxyKeys.status).toEqual(["proxyStatus"]);
    expect(proxyKeys.takeoverStatus).toEqual(["proxyTakeoverStatus"]);
    expect(proxyKeys.globalConfig).toEqual(["globalProxyConfig"]);
    expect(proxyKeys.appConfig("claude")).toEqual(["appProxyConfig", "claude"]);
  });

  it("shows interpolated address and port after proxy server starts", async () => {
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useProxyStatus(), { wrapper });

    await waitFor(() => {
      expect(result.current.status).toBeDefined();
    });

    await act(async () => {
      await result.current.startProxyServer();
    });

    expect(toastSuccessMock).toHaveBeenCalledWith(
      "Routing service started - 127.0.0.1:15721",
      { closeButton: true },
    );

    await act(async () => {
      await result.current.stopProxyServer();
    });

    expect(invokeMock).toHaveBeenCalledWith("start_proxy_server");
    expect(invokeMock).toHaveBeenCalledWith("stop_proxy_server");
  });

  it("names the apps of a partial restore and refreshes takeover status", async () => {
    const partial =
      "Could not restore the live config of: codex; they stay routed (codex: bad backup)";
    const base = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((command: string, ...rest: unknown[]) =>
      command === "stop_proxy_with_restore"
        ? Promise.reject(partial)
        : base(command, ...rest),
    );
    const { wrapper, queryClient } = createWrapper();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    const { result } = renderHook(() => useProxyStatus(), { wrapper });

    await act(async () => {
      await result.current.stopWithRestore().catch(() => undefined);
    });

    expect(toastErrorMock).toHaveBeenCalledWith(
      expect.stringContaining("codex"),
    );
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: proxyKeys.takeoverStatus,
    });
  });
});
