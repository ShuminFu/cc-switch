import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ProfilesResponse } from "@/lib/api/profiles";
import { useApplyProfileMutation } from "@/lib/query/profiles";

const apiMocks = vi.hoisted(() => ({
  apply: vi.fn(),
  updateTrayMenu: vi.fn(),
}));

vi.mock("@/lib/api", () => ({
  profilesApi: {
    apply: (...args: unknown[]) => apiMocks.apply(...args),
  },
  providersApi: {
    updateTrayMenu: (...args: unknown[]) => apiMocks.updateTrayMenu(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), warning: vi.fn(), error: vi.fn() },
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
  return { queryClient, wrapper, invalidateSpy };
}

beforeEach(() => {
  apiMocks.apply.mockReset().mockResolvedValue([]);
  apiMocks.updateTrayMenu.mockReset().mockResolvedValue(true);
});

describe("useApplyProfileMutation", () => {
  it("leaves profile / mcp / skills refresh to the profile-applied event", async () => {
    const { wrapper, invalidateSpy } = createWrapper();
    const { result } = renderHook(() => useApplyProfileMutation(), {
      wrapper,
    });

    await act(async () => {
      await result.current.mutateAsync({ id: "profile-1", scope: "claude" });
    });

    expect(apiMocks.apply).toHaveBeenCalledWith("profile-1", "claude");
    const keys = invalidateSpy.mock.calls.map(([filters]) => filters?.queryKey);
    expect(keys).toEqual([
      ["providers", "claude"],
      ["providers", "codex"],
    ]);
    expect(apiMocks.updateTrayMenu).toHaveBeenCalledTimes(1);
  });

  it("shows the applied profile as current before the profile-applied event arrives", async () => {
    const { queryClient, wrapper, invalidateSpy } = createWrapper();
    const cached: ProfilesResponse = {
      profiles: [],
      currentIds: { claude: "old", claudeDesktop: "desk", codex: "cx" },
    };
    queryClient.setQueryData(["profiles"], cached);
    const { result } = renderHook(() => useApplyProfileMutation(), {
      wrapper,
    });

    await act(async () => {
      await result.current.mutateAsync({
        id: "profile-2",
        scope: "claude-desktop",
      });
    });

    expect(
      queryClient.getQueryData<ProfilesResponse>(["profiles"])?.currentIds,
    ).toEqual({ claude: "old", claudeDesktop: "profile-2", codex: "cx" });
    expect(invalidateSpy).not.toHaveBeenCalledWith({
      queryKey: ["profiles"],
    });
  });
});
