import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useDeleteMcpServer, useToggleMcpApp } from "@/hooks/useMcp";
import { mcpKeys } from "@/lib/query/keys";

const apiMocks = vi.hoisted(() => ({
  deleteUnifiedServer: vi.fn(),
  toggleApp: vi.fn(),
}));

vi.mock("@/lib/api/mcp", () => ({
  mcpApi: {
    deleteUnifiedServer: (...args: unknown[]) =>
      apiMocks.deleteUnifiedServer(...args),
    toggleApp: (...args: unknown[]) => apiMocks.toggleApp(...args),
  },
}));

function createWrapper() {
  const queryClient = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  });
  const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return { wrapper, invalidateSpy };
}

// The backend applies MCP changes per app on a best-effort basis: when one app
// fails, the DB has still changed (a failed delete keeps the row narrowed to the
// failing apps), so the list must be refreshed on errors too.
describe("MCP mutations refresh the server list even when they fail", () => {
  beforeEach(() => {
    apiMocks.deleteUnifiedServer.mockReset();
    apiMocks.toggleApp.mockReset();
  });

  it("delete", async () => {
    apiMocks.deleteUnifiedServer.mockRejectedValue(
      new Error("gemini: broken settings.json"),
    );
    const { wrapper, invalidateSpy } = createWrapper();
    const { result } = renderHook(() => useDeleteMcpServer(), { wrapper });

    await act(async () => {
      await expect(result.current.mutateAsync("fs")).rejects.toThrow("gemini");
    });
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: mcpKeys.list });
  });

  it("toggle", async () => {
    apiMocks.toggleApp.mockRejectedValue(new Error("gemini: broken"));
    const { wrapper, invalidateSpy } = createWrapper();
    const { result } = renderHook(() => useToggleMcpApp(), { wrapper });

    await act(async () => {
      await expect(
        result.current.mutateAsync({
          serverId: "fs",
          app: "gemini",
          enabled: true,
        }),
      ).rejects.toThrow();
    });
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: mcpKeys.list });
  });
});
