import type { ReactNode } from "react";
import { renderHook, act, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, it, expect, vi, beforeEach } from "vitest";
import { useProviderActions } from "@/hooks/useProviderActions";
import type { Provider, UsageScript } from "@/types";
import { makeProvider } from "../factories";
import { mutationKeys, queryKeys } from "@/lib/query/keys";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastInfoMock = vi.fn();
const toastWarningMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    info: (...args: unknown[]) => toastInfoMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
  },
}));

const addProviderMutateAsync = vi.fn();
const updateProviderMutateAsync = vi.fn();
const deleteProviderMutateAsync = vi.fn();
const switchProviderMutateAsync = vi.fn();

const addProviderMutation = {
  mutateAsync: addProviderMutateAsync,
  isPending: false,
};
const updateProviderMutation = {
  mutateAsync: updateProviderMutateAsync,
  isPending: false,
};
const deleteProviderMutation = {
  mutateAsync: deleteProviderMutateAsync,
  isPending: false,
};
const switchProviderMutation = {
  mutateAsync: switchProviderMutateAsync,
  isPending: false,
};

const useAddProviderMutationMock = vi.fn(() => addProviderMutation);
const useUpdateProviderMutationMock = vi.fn(() => updateProviderMutation);
const useDeleteProviderMutationMock = vi.fn(() => deleteProviderMutation);
const useSwitchProviderMutationMock = vi.fn(() => switchProviderMutation);

vi.mock("@/lib/query", () => ({
  useAddProviderMutation: () => useAddProviderMutationMock(),
  useUpdateProviderMutation: () => useUpdateProviderMutationMock(),
  useDeleteProviderMutation: () => useDeleteProviderMutationMock(),
  useSwitchProviderMutation: () => useSwitchProviderMutationMock(),
}));

const providersApiUpdateMock = vi.fn();
const providersApiUpdateTrayMenuMock = vi.fn();
const piApiUpdateProviderUsageScriptMock = vi.fn();
const settingsApiGetMock = vi.fn();
const settingsApiApplyMock = vi.fn();
const openclawApiGetModelCatalogMock = vi.fn();
const openclawApiGetDefaultModelMock = vi.fn();
const openclawApiSetDefaultModelMock = vi.fn();
const openclawApiSetModelCatalogMock = vi.fn();

vi.mock("@/lib/api", () => ({
  piApi: {
    updateProviderUsageScript: (...args: unknown[]) =>
      piApiUpdateProviderUsageScriptMock(...args),
  },
  providersApi: {
    update: (...args: unknown[]) => providersApiUpdateMock(...args),
    updateTrayMenu: (...args: unknown[]) =>
      providersApiUpdateTrayMenuMock(...args),
  },
  settingsApi: {
    get: (...args: unknown[]) => settingsApiGetMock(...args),
    applyClaudePluginConfig: (...args: unknown[]) =>
      settingsApiApplyMock(...args),
  },
  openclawApi: {
    getModelCatalog: (...args: unknown[]) =>
      openclawApiGetModelCatalogMock(...args),
    getDefaultModel: (...args: unknown[]) =>
      openclawApiGetDefaultModelMock(...args),
    setDefaultModel: (...args: unknown[]) =>
      openclawApiSetDefaultModelMock(...args),
    setModelCatalog: (...args: unknown[]) =>
      openclawApiSetModelCatalogMock(...args),
  },
}));

interface WrapperProps {
  children: ReactNode;
}

function createWrapper() {
  const queryClient = new QueryClient();

  const wrapper = ({ children }: WrapperProps) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );

  return { wrapper, queryClient };
}

function createProvider(overrides: Partial<Provider> = {}): Provider {
  return makeProvider(
    {
      id: "provider-1",
      name: "Test Provider",
      category: "official",
      ...overrides,
    },
    { emptyConfig: true },
  );
}

beforeEach(() => {
  addProviderMutateAsync.mockReset();
  updateProviderMutateAsync.mockReset();
  deleteProviderMutateAsync.mockReset();
  switchProviderMutateAsync.mockReset();
  providersApiUpdateMock.mockReset();
  providersApiUpdateTrayMenuMock.mockReset();
  piApiUpdateProviderUsageScriptMock.mockReset();
  settingsApiGetMock.mockReset();
  settingsApiApplyMock.mockReset();
  openclawApiGetModelCatalogMock.mockReset();
  openclawApiGetDefaultModelMock.mockReset();
  openclawApiSetDefaultModelMock.mockReset();
  openclawApiSetModelCatalogMock.mockReset();
  toastSuccessMock.mockReset();
  toastErrorMock.mockReset();
  toastInfoMock.mockReset();
  toastWarningMock.mockReset();

  addProviderMutation.isPending = false;
  updateProviderMutation.isPending = false;
  deleteProviderMutation.isPending = false;
  switchProviderMutation.isPending = false;

  useAddProviderMutationMock.mockClear();
  useUpdateProviderMutationMock.mockClear();
  useDeleteProviderMutationMock.mockClear();
  useSwitchProviderMutationMock.mockClear();
});

describe("useProviderActions", () => {
  it("should trigger mutation when calling addProvider", async () => {
    addProviderMutateAsync.mockResolvedValueOnce(undefined);
    const { wrapper } = createWrapper();
    const providerInput = {
      name: "New Provider",
      settingsConfig: { token: "abc" },
    } as Omit<Provider, "id">;

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.addProvider(providerInput);
    });

    expect(addProviderMutateAsync).toHaveBeenCalledTimes(1);
    expect(addProviderMutateAsync).toHaveBeenCalledWith(providerInput);
  });

  it("should update tray menu when calling updateProvider", async () => {
    updateProviderMutateAsync.mockResolvedValueOnce(undefined);
    providersApiUpdateTrayMenuMock.mockResolvedValueOnce(true);
    const { wrapper } = createWrapper();
    const provider = createProvider();

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.updateProvider(provider);
    });

    expect(updateProviderMutateAsync).toHaveBeenCalledWith({
      provider,
      originalId: undefined,
    });
    expect(providersApiUpdateTrayMenuMock).toHaveBeenCalledTimes(1);
  });

  it("should not request plugin sync when switching non-Claude provider", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    const { wrapper } = createWrapper();
    const provider = createProvider({ category: "custom" });

    const { result } = renderHook(() => useProviderActions("codex"), {
      wrapper,
    });

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(switchProviderMutateAsync).toHaveBeenCalledWith(provider.id);
    expect(settingsApiGetMock).not.toHaveBeenCalled();
    expect(settingsApiApplyMock).not.toHaveBeenCalled();
    expect(toastSuccessMock).toHaveBeenCalledWith(
      "Switched successfully. Restart the client to apply changes.",
      { closeButton: true },
    );
  });

  it("offers Undo after a switch that switches back to the previous provider (FE-ARCH-17)", async () => {
    switchProviderMutateAsync.mockResolvedValue(undefined);
    const { wrapper, queryClient } = createWrapper();
    queryClient.setQueryData(queryKeys.providers.byApp("claude"), {
      providers: {},
      currentProviderId: "old-one",
    });
    const provider = createProvider({ id: "new-one", category: "custom" });

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });
    await act(async () => {
      await result.current.switchProvider(provider);
    });

    const options = toastSuccessMock.mock.calls[0]?.[1] as {
      action?: { label: string; onClick: () => void };
    };
    expect(options.action?.label).toBe("Undo");
    await act(async () => {
      options.action?.onClick();
      await Promise.resolve();
    });
    expect(switchProviderMutateAsync).toHaveBeenLastCalledWith("old-one");
  });

  it("Undo re-syncs the Claude plugin config for the previous provider (review S32)", async () => {
    switchProviderMutateAsync.mockResolvedValue(undefined);
    settingsApiGetMock.mockResolvedValue({
      enableClaudePluginIntegration: true,
    });
    settingsApiApplyMock.mockResolvedValue(true);
    const { wrapper, queryClient } = createWrapper();
    const official = createProvider({ id: "official", category: "official" });
    const thirdParty = createProvider({ id: "third", category: "custom" });
    queryClient.setQueryData(queryKeys.providers.byApp("claude"), {
      providers: { official, third: thirdParty },
      currentProviderId: "official",
    });

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });
    await act(async () => {
      await result.current.switchProvider(thirdParty);
    });
    expect(settingsApiApplyMock).toHaveBeenLastCalledWith({ official: false });

    const options = toastSuccessMock.mock.calls[0]?.[1] as {
      action?: { label: string; onClick: () => void };
    };
    await act(async () => {
      options.action?.onClick();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(switchProviderMutateAsync).toHaveBeenLastCalledWith("official");
    expect(settingsApiApplyMock).toHaveBeenLastCalledWith({ official: true });
    expect(settingsApiApplyMock).toHaveBeenCalledTimes(2);
  });

  it("Undo to an official provider is blocked during takeover like a normal switch (CCS-070)", async () => {
    switchProviderMutateAsync.mockResolvedValue(undefined);
    const { wrapper, queryClient } = createWrapper();
    const official = createProvider({ id: "official", category: "official" });
    const thirdParty = createProvider({ id: "third", category: "custom" });
    queryClient.setQueryData(queryKeys.providers.byApp("claude"), {
      providers: { official, third: thirdParty },
      currentProviderId: "official",
    });

    const { result } = renderHook(
      () => useProviderActions("claude", true, true),
      { wrapper },
    );
    await act(async () => {
      await result.current.switchProvider(thirdParty);
    });
    const options = toastSuccessMock.mock.calls[0]?.[1] as {
      action?: { label: string; onClick: () => void };
    };
    expect(options.action?.label).toBe("Undo");
    switchProviderMutateAsync.mockClear();

    await act(async () => {
      options.action?.onClick();
      await Promise.resolve();
    });
    expect(switchProviderMutateAsync).not.toHaveBeenCalled();
    expect(toastErrorMock).toHaveBeenCalledWith(
      expect.stringContaining("official"),
      expect.anything(),
    );
  });

  it("reports a switch started by another instance as pending (CCS-070)", async () => {
    const { wrapper, queryClient } = createWrapper();
    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });
    expect(result.current.isLoading).toBe(false);

    let finish!: () => void;
    const mutation = queryClient.getMutationCache().build(queryClient, {
      mutationKey: mutationKeys.switchProvider("claude"),
      mutationFn: () => new Promise<void>((resolve) => (finish = resolve)),
    });
    let running!: Promise<unknown>;
    await act(async () => {
      running = mutation.execute(undefined);
      await Promise.resolve();
    });
    await waitFor(() => expect(result.current.isLoading).toBe(true));

    await act(async () => {
      finish();
      await running;
    });
    await waitFor(() => expect(result.current.isLoading).toBe(false));
  });

  it("warns but still switches providers that require proxy when proxy is not running", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    const { wrapper } = createWrapper();
    const provider = createProvider({
      category: "custom",
      meta: {
        apiFormat: "openai_chat",
      },
    });

    const { result } = renderHook(() => useProviderActions("claude", false), {
      wrapper,
    });

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(toastWarningMock).toHaveBeenCalledTimes(1);
    expect(switchProviderMutateAsync).toHaveBeenCalledWith(provider.id);
  });

  it("warns but still switches Codex full URL providers when proxy is not running", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    const { wrapper } = createWrapper();
    const provider = createProvider({
      category: "custom",
      meta: {
        isFullUrl: true,
      },
    });

    const { result } = renderHook(() => useProviderActions("codex", false), {
      wrapper,
    });

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(toastWarningMock).toHaveBeenCalledTimes(1);
    expect(switchProviderMutateAsync).toHaveBeenCalledWith(provider.id);
  });

  it("warns when switching a Codex Anthropic-format provider without proxy", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    const { wrapper } = createWrapper();
    const provider = createProvider({
      category: "custom",
      meta: { apiFormat: "anthropic" },
    });

    const { result } = renderHook(() => useProviderActions("codex", false), {
      wrapper,
    });

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(toastWarningMock).toHaveBeenCalledWith(
      expect.stringContaining("Anthropic Messages"),
    );
    expect(switchProviderMutateAsync).toHaveBeenCalledWith(provider.id);
  });

  it("warns for Grok providers that require the Responses router", async () => {
    switchProviderMutateAsync.mockResolvedValue(undefined);
    const { wrapper } = createWrapper();
    const providers = [
      createProvider({
        id: "grok-chat",
        category: "custom",
        meta: { apiFormat: "openai_chat" },
      }),
      createProvider({
        id: "grok-anthropic",
        category: "custom",
        meta: { apiFormat: "anthropic" },
      }),
      createProvider({
        id: "grok-full-url",
        category: "custom",
        meta: { isFullUrl: true },
      }),
    ];

    const { result } = renderHook(
      () => useProviderActions("grokbuild", false),
      { wrapper },
    );

    for (const provider of providers) {
      await act(async () => {
        await result.current.switchProvider(provider);
      });
    }

    expect(toastWarningMock).toHaveBeenCalledTimes(3);
    expect(switchProviderMutateAsync).toHaveBeenCalledTimes(3);
  });

  it("warns for managed OAuth until the current Code app is taken over", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    const { wrapper } = createWrapper();
    const provider = createProvider({
      category: "custom",
      meta: {
        providerType: "codex_oauth",
        apiFormat: "openai_responses",
      },
    });

    const { result } = renderHook(
      () => useProviderActions("codex", true, false),
      { wrapper },
    );

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(toastWarningMock).toHaveBeenCalledWith(
      expect.stringContaining("managed OAuth"),
    );
    expect(switchProviderMutateAsync).toHaveBeenCalledWith(provider.id);
  });

  it("does not warn for managed OAuth after the current Code app is taken over", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    const { wrapper } = createWrapper();
    const provider = createProvider({
      category: "custom",
      meta: {
        providerType: "codex_oauth",
        apiFormat: "openai_responses",
      },
    });

    const { result } = renderHook(
      () => useProviderActions("codex", true, true),
      { wrapper },
    );

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(toastWarningMock).not.toHaveBeenCalled();
    expect(switchProviderMutateAsync).toHaveBeenCalledWith(provider.id);
  });

  it("uses proxy process readiness for Claude Desktop routing", async () => {
    switchProviderMutateAsync.mockResolvedValue(undefined);
    const { wrapper } = createWrapper();
    const provider = createProvider({
      category: "custom",
      meta: { claudeDesktopMode: "proxy" },
    });

    const { result, rerender } = renderHook(
      ({ isProxyRunning }) =>
        useProviderActions("claude-desktop", isProxyRunning, false),
      { initialProps: { isProxyRunning: true }, wrapper },
    );

    await act(async () => {
      await result.current.switchProvider(provider);
    });
    expect(toastWarningMock).not.toHaveBeenCalled();

    rerender({ isProxyRunning: false });
    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(toastWarningMock).toHaveBeenCalledTimes(1);
    expect(toastWarningMock).toHaveBeenCalledWith(
      expect.stringContaining("Claude Desktop local routing mode"),
    );
  });

  it("allows the native Codex official provider during takeover", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    const { wrapper } = createWrapper();
    const provider = createProvider({
      id: "codex-official",
      category: "official",
    });

    const { result } = renderHook(
      () => useProviderActions("codex", true, true),
      { wrapper },
    );

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(switchProviderMutateAsync).toHaveBeenCalledWith("codex-official");
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("continues blocking other official providers during takeover", async () => {
    const { wrapper } = createWrapper();
    const provider = createProvider({
      id: "claude-official",
      category: "official",
    });

    const { result } = renderHook(
      () => useProviderActions("claude", true, true),
      { wrapper },
    );

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(switchProviderMutateAsync).not.toHaveBeenCalled();
    expect(toastErrorMock).toHaveBeenCalledTimes(1);
  });

  it("allows a managed Codex Official card during takeover", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    const { wrapper } = createWrapper();
    const provider = createProvider({
      id: "generated-uuid",
      category: "official",
      settingsConfig: { auth: {}, config: "" },
      meta: {
        providerType: "codex_oauth",
        authBinding: {
          source: "managed_account",
          authProvider: "codex_oauth",
          accountId: "acct-managed",
        },
      },
    });
    const { result } = renderHook(
      () => useProviderActions("codex", true, true),
      { wrapper },
    );

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(switchProviderMutateAsync).toHaveBeenCalledWith("generated-uuid");
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("should sync plugin config when switching Claude provider with integration enabled", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    settingsApiGetMock.mockResolvedValueOnce({
      enableClaudePluginIntegration: true,
    });
    settingsApiApplyMock.mockResolvedValueOnce(true);
    const { wrapper } = createWrapper();
    const provider = createProvider({ category: "official" });

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(switchProviderMutateAsync).toHaveBeenCalledWith(provider.id);
    expect(settingsApiGetMock).toHaveBeenCalledTimes(1);
    expect(settingsApiApplyMock).toHaveBeenCalledWith({ official: true });
  });

  it("should not call applyClaudePluginConfig when integration is disabled", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    settingsApiGetMock.mockResolvedValueOnce({
      enableClaudePluginIntegration: false,
    });
    const { wrapper } = createWrapper();
    const provider = createProvider();

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(settingsApiGetMock).toHaveBeenCalledTimes(1);
    expect(settingsApiApplyMock).not.toHaveBeenCalled();
  });

  it("should show error toast when plugin sync fails with error message", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    settingsApiGetMock.mockResolvedValueOnce({
      enableClaudePluginIntegration: true,
    });
    settingsApiApplyMock.mockRejectedValueOnce(new Error("Sync failed"));
    const { wrapper } = createWrapper();
    const provider = createProvider();

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastErrorMock.mock.calls[0]?.[0]).toBe("Sync failed");
  });

  it("propagates updateProvider errors", async () => {
    updateProviderMutateAsync.mockRejectedValueOnce(new Error("update failed"));
    const { wrapper } = createWrapper();
    const provider = createProvider();

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await expect(
      act(async () => {
        await result.current.updateProvider(provider);
      }),
    ).rejects.toThrow("update failed");
  });

  it("should use default error message when plugin sync fails without error message", async () => {
    switchProviderMutateAsync.mockResolvedValueOnce(undefined);
    settingsApiGetMock.mockResolvedValueOnce({
      enableClaudePluginIntegration: true,
    });
    settingsApiApplyMock.mockRejectedValueOnce(new Error(""));
    const { wrapper } = createWrapper();
    const provider = createProvider();

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.switchProvider(provider);
    });

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastErrorMock.mock.calls[0]?.[0]).toBe("Sync Claude plugin failed");
  });

  it("handles mutation errors when plugin sync is skipped", async () => {
    switchProviderMutateAsync.mockRejectedValueOnce(new Error("switch failed"));
    const { wrapper } = createWrapper();
    const provider = createProvider();

    const { result } = renderHook(() => useProviderActions("codex"), {
      wrapper,
    });

    await expect(
      result.current.switchProvider(provider),
    ).resolves.toBeUndefined();
    expect(settingsApiGetMock).not.toHaveBeenCalled();
    expect(settingsApiApplyMock).not.toHaveBeenCalled();
  });

  it("should call delete mutation when calling deleteProvider", async () => {
    deleteProviderMutateAsync.mockResolvedValueOnce(undefined);
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.deleteProvider("provider-2");
    });

    expect(deleteProviderMutateAsync).toHaveBeenCalledWith("provider-2");
  });

  it("should update provider and refresh cache when saveUsageScript succeeds", async () => {
    providersApiUpdateMock.mockResolvedValueOnce(true);
    const { wrapper, queryClient } = createWrapper();
    const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");

    const provider = createProvider({
      meta: {
        usage_script: {
          enabled: false,
          language: "javascript",
          code: "",
        },
      },
    });

    const script: UsageScript = {
      enabled: true,
      language: "javascript",
      code: "return { success: true };",
      timeout: 5,
    };

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.saveUsageScript(provider, script);
    });

    expect(providersApiUpdateMock).toHaveBeenCalledWith(
      {
        ...provider,
        meta: {
          ...provider.meta,
          usage_script: script,
        },
      },
      "claude",
    );
    expect(invalidateSpy).toHaveBeenCalledWith({
      queryKey: ["providers", "claude"],
    });
    expect(toastSuccessMock).toHaveBeenCalledTimes(1);
  });

  it("should show error toast when saveUsageScript fails with error message", async () => {
    providersApiUpdateMock.mockRejectedValueOnce(new Error("Save failed"));
    const { wrapper } = createWrapper();
    const provider = createProvider();
    const script: UsageScript = {
      enabled: true,
      language: "javascript",
      code: "return {}",
    };

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.saveUsageScript(provider, script);
    });

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastErrorMock.mock.calls[0]?.[0]).toBe("Save failed");
  });

  it("saves Pi usage metadata without updating the native provider config", async () => {
    piApiUpdateProviderUsageScriptMock.mockResolvedValueOnce(true);
    const { wrapper } = createWrapper();
    const provider = createProvider({
      settingsConfig: {
        name: "Pi provider",
        futureField: { preserve: true },
      },
    });
    const script: UsageScript = {
      enabled: true,
      language: "javascript",
      code: "return {}",
    };

    const { result } = renderHook(() => useProviderActions("pi"), {
      wrapper,
    });

    await act(async () => {
      await result.current.saveUsageScript(provider, script);
    });

    expect(piApiUpdateProviderUsageScriptMock).toHaveBeenCalledWith(
      provider.id,
      script,
    );
    expect(providersApiUpdateMock).not.toHaveBeenCalled();
  });

  it("should use default error message when saveUsageScript fails without error message", async () => {
    providersApiUpdateMock.mockRejectedValueOnce(new Error(""));
    const { wrapper } = createWrapper();
    const provider = createProvider();
    const script: UsageScript = {
      enabled: true,
      language: "javascript",
      code: "return {}",
    };

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await act(async () => {
      await result.current.saveUsageScript(provider, script);
    });

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastErrorMock.mock.calls[0]?.[0]).toBe(
      "Failed to save usage query configuration",
    );
  });

  it("propagates addProvider errors to caller", async () => {
    addProviderMutateAsync.mockRejectedValueOnce(new Error("add failed"));
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await expect(
      act(async () => {
        await result.current.addProvider({
          name: "temp",
          settingsConfig: {},
        } as Omit<Provider, "id">);
      }),
    ).rejects.toThrow("add failed");
  });

  it("propagates deleteProvider errors to caller", async () => {
    deleteProviderMutateAsync.mockRejectedValueOnce(new Error("delete failed"));
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await expect(
      act(async () => {
        await result.current.deleteProvider("provider-2");
      }),
    ).rejects.toThrow("delete failed");
  });

  it("handles switch mutation errors silently", async () => {
    switchProviderMutateAsync.mockRejectedValueOnce(new Error("switch failed"));
    const { wrapper } = createWrapper();
    const provider = createProvider();

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    await result.current.switchProvider(provider);

    expect(settingsApiGetMock).not.toHaveBeenCalled();
    expect(settingsApiApplyMock).not.toHaveBeenCalled();
  });

  it("should track pending state of all mutations in isLoading", () => {
    addProviderMutation.isPending = true;
    const { wrapper } = createWrapper();

    const { result } = renderHook(() => useProviderActions("claude"), {
      wrapper,
    });

    expect(result.current.isLoading).toBe(true);
  });

  it("sets the first OpenClaw model without inventing a fallback chain", async () => {
    openclawApiSetDefaultModelMock.mockResolvedValueOnce({
      backupPath: "/tmp/openclaw-backup.json5",
      warnings: [],
    });

    const { wrapper } = createWrapper();
    const provider = createProvider({
      settingsConfig: {
        models: [{ id: "gpt-4.1" }, { id: "gpt-4.1-mini" }],
      },
    });

    const { result } = renderHook(() => useProviderActions("openclaw"), {
      wrapper,
    });

    await act(async () => {
      await result.current.setAsDefaultModel(provider);
    });

    expect(openclawApiSetDefaultModelMock).toHaveBeenCalledWith({
      primary: "provider-1/gpt-4.1",
    });
    expect(toastSuccessMock).toHaveBeenCalledTimes(1);
    expect(toastSuccessMock.mock.calls[0]?.[1]).toEqual({ closeButton: true });
  });

  it("sets the explicitly selected OpenClaw model and preserves existing fallbacks", async () => {
    openclawApiGetDefaultModelMock.mockResolvedValueOnce({
      primary: "other/old-primary",
      fallbacks: ["provider-1/gpt-4.1-mini", "other/fallback"],
      customPolicy: "preserve-me",
    });
    openclawApiSetDefaultModelMock.mockResolvedValueOnce({
      warnings: [],
    });

    const { wrapper } = createWrapper();
    const provider = createProvider({
      settingsConfig: {
        models: [{ id: "gpt-4.1" }, { id: "gpt-4.1-mini" }],
      },
    });

    const { result } = renderHook(() => useProviderActions("openclaw"), {
      wrapper,
    });

    await act(async () => {
      await result.current.setAsDefaultModel(provider, "gpt-4.1-mini");
    });

    expect(openclawApiSetDefaultModelMock).toHaveBeenCalledWith({
      primary: "provider-1/gpt-4.1-mini",
      fallbacks: ["other/fallback"],
      customPolicy: "preserve-me",
    });
  });
});
it("clears loading flag when all mutations idle", () => {
  addProviderMutation.isPending = false;
  updateProviderMutation.isPending = false;
  deleteProviderMutation.isPending = false;
  switchProviderMutation.isPending = false;

  const { wrapper } = createWrapper();
  const { result } = renderHook(() => useProviderActions("claude"), {
    wrapper,
  });

  expect(result.current.isLoading).toBe(false);
});

it("warns with a retry when OpenClaw model registration fails (FE-PROV-50)", async () => {
  addProviderMutateAsync.mockResolvedValue(undefined);
  openclawApiGetModelCatalogMock.mockResolvedValue({});
  openclawApiSetModelCatalogMock
    .mockRejectedValueOnce(new Error("catalog locked"))
    .mockResolvedValueOnce(undefined);
  openclawApiGetDefaultModelMock.mockResolvedValue({ primary: "x/y" });
  const { wrapper } = createWrapper();
  const { result } = renderHook(() => useProviderActions("openclaw"), {
    wrapper,
  });

  await act(async () => {
    await result.current.addProvider({
      name: "Relay",
      settingsConfig: {},
      suggestedDefaults: {
        model: { primary: "relay/m1" },
        modelCatalog: { "relay/m1": { alias: "m1" } },
      },
    } as never);
  });

  expect(addProviderMutateAsync).toHaveBeenCalledTimes(1);
  expect(toastWarningMock).toHaveBeenCalledTimes(1);
  const [message, options] = toastWarningMock.mock.calls[0] as [
    string,
    { action: { onClick: () => void } },
  ];
  expect(message).toContain("catalog locked");

  await act(async () => {
    options.action.onClick();
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
  expect(openclawApiSetModelCatalogMock).toHaveBeenCalledTimes(2);
  expect(toastSuccessMock).toHaveBeenCalled();
});
