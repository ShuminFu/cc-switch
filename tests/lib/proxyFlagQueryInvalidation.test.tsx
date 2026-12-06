import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useSetProxyTakeoverForApp } from "@/lib/query/proxy";
import { useSetAutoFailoverEnabled } from "@/lib/query/failover";
import { createTestQueryClient } from "../utils/testQueryClient";

const invokeMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      typeof options?.defaultValue === "string" ? options.defaultValue : key,
  }),
}));

function createWrapper() {
  const queryClient = createTestQueryClient();
  const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");

  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );

  return { wrapper, invalidateSpy };
}

// The per-app config cache feeds AutoFailoverConfigPanel; leaving it stale after a
// flag toggle used to let a later timeout save write the old flags back.
describe("proxy flag mutations refresh the per-app proxy config cache", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(null);
  });

  it("useSetProxyTakeoverForApp invalidates appProxyConfig for the app", async () => {
    const { wrapper, invalidateSpy } = createWrapper();
    const { result } = renderHook(() => useSetProxyTakeoverForApp(), {
      wrapper,
    });

    await act(async () => {
      await result.current.mutateAsync({ appType: "claude", enabled: true });
    });

    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["appProxyConfig", "claude"],
    });
  });

  it("useSetAutoFailoverEnabled invalidates appProxyConfig on success", async () => {
    const { wrapper, invalidateSpy } = createWrapper();
    const { result } = renderHook(() => useSetAutoFailoverEnabled(), {
      wrapper,
    });

    await act(async () => {
      await result.current.mutateAsync({ appType: "gemini", enabled: true });
    });

    expect(invokeMock).toHaveBeenCalledWith("set_auto_failover_enabled", {
      appType: "gemini",
      enabled: true,
    });
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["appProxyConfig", "gemini"],
    });
  });

  it("useSetAutoFailoverEnabled invalidates appProxyConfig on failure", async () => {
    invokeMock.mockRejectedValueOnce(new Error("requires takeover"));
    const { wrapper, invalidateSpy } = createWrapper();
    const { result } = renderHook(() => useSetAutoFailoverEnabled(), {
      wrapper,
    });

    await act(async () => {
      await expect(
        result.current.mutateAsync({ appType: "codex", enabled: true }),
      ).rejects.toThrow("requires takeover");
    });

    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["appProxyConfig", "codex"],
    });
  });
});
