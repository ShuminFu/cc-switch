import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  useAllMcpServers,
  useDeleteMcpServer,
  useImportMcpFromApps,
  useToggleMcpApp,
  useUpsertMcpServer,
} from "@/hooks/useMcp";
import type { McpServer } from "@/types";
import { createQueryWrapper } from "../utils/queryWrapper";

const mcpApiMock = vi.hoisted(() => ({
  getAllServers: vi.fn(),
  upsertUnifiedServer: vi.fn(),
  toggleApp: vi.fn(),
  deleteUnifiedServer: vi.fn(),
  importFromApps: vi.fn(),
}));

vi.mock("@/lib/api/mcp", () => ({ mcpApi: mcpApiMock }));

const server = {
  id: "fetch",
  name: "Fetch",
  server: { type: "stdio", command: "uvx" },
} as unknown as McpServer;

describe("useMcp hooks", () => {
  beforeEach(() => {
    Object.values(mcpApiMock).forEach((fn) => fn.mockReset());
    mcpApiMock.getAllServers.mockResolvedValue({ fetch: server });
  });

  it("loads all servers", async () => {
    const { wrapper } = createQueryWrapper();
    const { result } = renderHook(() => useAllMcpServers(), { wrapper });
    await waitFor(() => expect(result.current.isSuccess).toBe(true));
    expect(result.current.data).toEqual({ fetch: server });
  });

  it("upserts, toggles and deletes servers and invalidates the list", async () => {
    mcpApiMock.upsertUnifiedServer.mockResolvedValue(undefined);
    mcpApiMock.toggleApp.mockResolvedValue(undefined);
    mcpApiMock.deleteUnifiedServer.mockResolvedValue(true);
    const { wrapper, queryClient } = createQueryWrapper();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");

    const upsert = renderHook(() => useUpsertMcpServer(), { wrapper });
    await act(() => upsert.result.current.mutateAsync(server));
    expect(mcpApiMock.upsertUnifiedServer).toHaveBeenCalledWith(server);

    const toggle = renderHook(() => useToggleMcpApp(), { wrapper });
    await act(() =>
      toggle.result.current.mutateAsync({
        serverId: "fetch",
        app: "codex",
        enabled: true,
      }),
    );
    expect(mcpApiMock.toggleApp).toHaveBeenCalledWith("fetch", "codex", true);

    const del = renderHook(() => useDeleteMcpServer(), { wrapper });
    await act(() => del.result.current.mutateAsync("fetch"));
    expect(mcpApiMock.deleteUnifiedServer).toHaveBeenCalledWith("fetch");

    expect(invalidate).toHaveBeenCalledTimes(3);
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["mcp", "all"] });
  });

  it("refreshes the list even when importing from apps partially fails", async () => {
    mcpApiMock.importFromApps.mockRejectedValue(new Error("codex failed"));
    const { wrapper, queryClient } = createQueryWrapper();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");

    const { result } = renderHook(() => useImportMcpFromApps(), { wrapper });
    await act(async () => {
      await expect(result.current.mutateAsync()).rejects.toThrow(
        "codex failed",
      );
    });

    expect(invalidate).toHaveBeenCalledWith({ queryKey: ["mcp", "all"] });
  });
});
