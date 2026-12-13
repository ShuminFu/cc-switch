import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useSwitchProviderMutation } from "@/lib/query/mutations";

const apiMocks = vi.hoisted(() => ({
  switch: vi.fn(),
  updateTrayMenu: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  providersApi: {
    switch: (...args: unknown[]) => apiMocks.switch(...args),
    updateTrayMenu: (...args: unknown[]) => apiMocks.updateTrayMenu(...args),
  },
  sessionsApi: {},
  settingsApi: {},
}));

vi.mock("@/hooks/useHermes", () => ({
  invalidateHermesProviderCaches: vi.fn(),
}));

vi.mock("@/hooks/useOpenClaw", () => ({
  openclawKeys: {
    health: ["openclaw", "health"],
    liveProviderIds: ["openclaw", "liveProviderIds"],
    defaultModel: ["openclaw", "defaultModel"],
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (_key: string, options?: { defaultValue?: string }) =>
      options?.defaultValue ?? _key,
  }),
}));

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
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

beforeEach(() => {
  apiMocks.switch.mockReset();
  apiMocks.updateTrayMenu.mockReset().mockResolvedValue(true);
});

describe("useSwitchProviderMutation", () => {
  it("invalidates the providers query when the switch fails", async () => {
    apiMocks.switch.mockRejectedValue(new Error("GEMINI_API_KEY missing"));
    const { wrapper, invalidateSpy } = createWrapper();
    const { result } = renderHook(() => useSwitchProviderMutation("gemini"), {
      wrapper,
    });

    await act(async () => {
      await expect(result.current.mutateAsync("b")).rejects.toThrow(
        "GEMINI_API_KEY missing",
      );
    });

    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["providers", "gemini"],
    });
    expect(apiMocks.updateTrayMenu).not.toHaveBeenCalled();
  });

  it("invalidates the providers query once on success", async () => {
    apiMocks.switch.mockResolvedValue({ warnings: [] });
    const { wrapper, invalidateSpy } = createWrapper();
    const { result } = renderHook(() => useSwitchProviderMutation("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.mutateAsync("a");
    });

    const providerCalls = invalidateSpy.mock.calls.filter(
      ([filters]) =>
        JSON.stringify(filters) ===
        JSON.stringify({ queryKey: ["providers", "claude"] }),
    );
    expect(providerCalls).toHaveLength(1);
    expect(apiMocks.updateTrayMenu).toHaveBeenCalledTimes(1);
  });
});
