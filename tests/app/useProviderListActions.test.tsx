import { renderHook, act } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Provider } from "@/types";

const { api, settings, toast } = vi.hoisted(() => ({
  api: {
    removeFromLiveConfig: vi.fn(),
    updateSortOrder: vi.fn(),
    openTerminal: vi.fn(),
    getOpenCodeLiveProviderIds: vi.fn(),
    getOpenClawLiveProviderIds: vi.fn(),
    getHermesLiveProviderIds: vi.fn(),
    updateTrayMenu: vi.fn(),
  },
  settings: { pickDirectory: vi.fn(), openExternal: vi.fn() },
  toast: { success: vi.fn(), error: vi.fn() },
}));
vi.mock("@/lib/api", () => ({ providersApi: api, settingsApi: settings }));
vi.mock("@/lib/query/omo", () => ({
  useDisableCurrentOmo: () => ({ mutate: vi.fn() }),
  useDisableCurrentOmoSlim: () => ({ mutate: vi.fn() }),
}));
vi.mock("sonner", () => ({ toast }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { useProviderListActions } from "@/app/useProviderListActions";
import { queryKeys } from "@/lib/query/keys";

const provider = (id: string, sortIndex?: number): Provider =>
  ({ id, name: id, settingsConfig: {}, sortIndex }) as Provider;

function setup(activeApp: any, providers: Record<string, Provider> = {}) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const invalidate = vi.spyOn(client, "invalidateQueries");
  const addProvider = vi.fn().mockResolvedValue(undefined);
  const deleteProvider = vi.fn().mockResolvedValue(undefined);
  const refetch = vi.fn().mockResolvedValue(undefined);
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  const { result } = renderHook(
    () =>
      useProviderListActions({
        activeApp,
        providers,
        addProvider: addProvider as any,
        deleteProvider: deleteProvider as any,
        refetch,
      }),
    { wrapper },
  );
  return { result, invalidate, addProvider, deleteProvider };
}

describe("useProviderListActions (REF-20)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  it("remove only drops from live config and refreshes the app's live ids", async () => {
    const { result, invalidate, deleteProvider } = setup("opencode");
    await act(() =>
      result.current.confirmProviderAction({
        provider: provider("a"),
        action: "remove",
      }),
    );
    expect(api.removeFromLiveConfig).toHaveBeenCalledWith("a", "opencode");
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: queryKeys.opencodeLiveProviderIds,
    });
    expect(deleteProvider).not.toHaveBeenCalled();
    expect(toast.success).toHaveBeenCalled();
  });

  it("delete goes through deleteProvider", async () => {
    const { result, deleteProvider } = setup("claude");
    await act(() =>
      result.current.confirmProviderAction({
        provider: provider("a"),
        action: "delete",
      }),
    );
    expect(deleteProvider).toHaveBeenCalledWith("a");
    expect(api.removeFromLiveConfig).not.toHaveBeenCalled();
  });

  it("duplicating in an additive app picks a key unused in DB and live config", async () => {
    api.getOpenCodeLiveProviderIds.mockResolvedValue(["a-copy"]);
    const { result, addProvider } = setup("opencode", { a: provider("a") });
    await act(() => result.current.duplicateProvider(provider("a")));
    const added = addProvider.mock.calls[0][0];
    expect(added.providerKey).toBe("a-copy-2");
    expect(added.addToLive).toBe(false);
  });

  it("does not duplicate when live ids cannot be read", async () => {
    api.getOpenCodeLiveProviderIds.mockRejectedValue(new Error("bad toml"));
    const { result, addProvider } = setup("opencode", { a: provider("a") });
    await act(() => result.current.duplicateProvider(provider("a")));
    expect(addProvider).not.toHaveBeenCalled();
    expect(toast.error).toHaveBeenCalledWith(
      "provider.duplicateLiveIdsLoadFailed: bad toml",
    );
  });

  it("stops duplicating when shifting sort order fails", async () => {
    api.updateSortOrder.mockRejectedValue(new Error("db"));
    const providers = { a: provider("a", 0), b: provider("b", 1) };
    const { result, addProvider } = setup("claude", providers);
    await act(() => result.current.duplicateProvider(providers.a));
    expect(api.updateSortOrder).toHaveBeenCalled();
    expect(addProvider).not.toHaveBeenCalled();
    expect(toast.error).toHaveBeenCalledWith("provider.sortUpdateFailed");
  });

  it("opening a terminal does nothing when the directory picker is cancelled", async () => {
    settings.pickDirectory.mockResolvedValue(null);
    const { result } = setup("claude");
    await act(() => result.current.openTerminal(provider("a")));
    expect(api.openTerminal).not.toHaveBeenCalled();
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("opens a terminal in the picked directory", async () => {
    settings.pickDirectory.mockResolvedValue("/work");
    const { result } = setup("claude");
    await act(() => result.current.openTerminal(provider("a")));
    expect(api.openTerminal).toHaveBeenCalledWith("a", "claude", {
      cwd: "/work",
    });
    expect(toast.success).toHaveBeenCalledWith("provider.terminalOpened");
  });

  it("reports link-open failures", async () => {
    settings.openExternal.mockRejectedValue(new Error("no browser"));
    const { result } = setup("claude");
    await act(() => result.current.openWebsite("https://x"));
    expect(toast.error).toHaveBeenCalledWith("no browser");
  });
});
