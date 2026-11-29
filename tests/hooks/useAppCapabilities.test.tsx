import { describe, it, expect, vi } from "vitest";
import { renderHook, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";

const getAppCapabilities = vi.fn();
vi.mock("@/lib/api/apps", () => ({
  appsApi: { getAppCapabilities: () => getAppCapabilities() },
}));

import { useMcpAppIds } from "@/hooks/useAppCapabilities";
import { MCP_APP_IDS } from "@/config/appConfig";

const caps = (mcp: boolean) => ({
  additive: false,
  mcp,
  skills: true,
  proxyTakeover: false,
  deeplinkProvider: true,
  sessions: true,
});

function wrapper({ children }: { children: ReactNode }) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

describe("FEAT-11: MCP matrix from backend capabilities", () => {
  it("lists only apps whose adapter supports MCP", async () => {
    getAppCapabilities.mockResolvedValue([
      { id: "claude", aliases: [], capabilities: caps(true) },
      { id: "claude-desktop", aliases: [], capabilities: caps(false) },
      { id: "codex", aliases: [], capabilities: caps(true) },
      { id: "openclaw", aliases: [], capabilities: caps(false) },
    ]);
    const { result } = renderHook(() => useMcpAppIds(), { wrapper });
    expect(result.current).toEqual(MCP_APP_IDS); // fallback while loading
    await waitFor(() => expect(result.current).toEqual(["claude", "codex"]));
  });
});
