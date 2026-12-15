import { Suspense, type ComponentType } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor, fireEvent } from "@testing-library/react";
import { describe, it, expect, beforeAll, beforeEach, vi } from "vitest";
import i18n from "i18next";
import zh from "@/i18n/locales/zh.json";
import { providersApi } from "@/lib/api/providers";
import {
  resetProviderState,
  setCurrentProviderId,
  setLiveProviderIds,
  setProviders,
} from "../msw/state";
import { emitTauriEvent } from "../msw/tauriMocks";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

// Lets a test make the next provider-change refresh reject (CCS-169).
const invalidateFailure = vi.hoisted(() => ({ next: null as unknown }));

vi.mock("@/lib/query/keys", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/query/keys")>();
  return {
    ...actual,
    invalidateAfterProviderChange: (
      ...args: Parameters<typeof actual.invalidateAfterProviderChange>
    ) => {
      if (invalidateFailure.next !== null) {
        const error = invalidateFailure.next;
        invalidateFailure.next = null;
        return Promise.reject(error);
      }
      return actual.invalidateAfterProviderChange(...args);
    },
  };
});

vi.mock("@/components/providers/ProviderList", () => ({
  ProviderList: ({
    providers,
    currentProviderId,
    onSwitch,
    onEdit,
    onDelete,
    onRemoveFromConfig,
    onDuplicate,
    onConfigureUsage,
    onOpenWebsite,
    onCreate,
  }: any) => (
    <div>
      <div data-testid="provider-list">{JSON.stringify(providers)}</div>
      <div data-testid="current-provider">{currentProviderId}</div>
      <button onClick={() => onSwitch(providers[currentProviderId])}>
        switch
      </button>
      <button onClick={() => onEdit(providers[currentProviderId])}>edit</button>
      <button onClick={() => onDuplicate(providers[currentProviderId])}>
        duplicate
      </button>
      <button onClick={() => onConfigureUsage(providers[currentProviderId])}>
        usage
      </button>
      <button onClick={() => onOpenWebsite("https://example.com")}>
        open-website
      </button>
      <button onClick={() => onCreate?.()}>create</button>
      <button onClick={() => onDelete?.(providers[currentProviderId])}>
        delete
      </button>
      <button
        onClick={() => onRemoveFromConfig?.(providers[currentProviderId])}
      >
        remove-from-config
      </button>
    </div>
  ),
}));

vi.mock("@/components/providers/AddProviderDialog", () => ({
  AddProviderDialog: ({ open, onOpenChange, onSubmit, appId }: any) =>
    open ? (
      <div data-testid="add-provider-dialog">
        <button
          onClick={() =>
            onSubmit({
              name: `New ${appId} Provider`,
              settingsConfig: {},
              category: "custom",
              sortIndex: 99,
            })
          }
        >
          confirm-add
        </button>
        <button onClick={() => onOpenChange(false)}>close-add</button>
      </div>
    ) : null,
}));

vi.mock("@/components/providers/EditProviderDialog", () => ({
  EditProviderDialog: ({ open, provider, onSubmit, onOpenChange }: any) =>
    open ? (
      <div data-testid="edit-provider-dialog">
        <button
          onClick={() =>
            onSubmit({
              provider: {
                ...provider,
                name: `${provider.name}-edited`,
              },
              originalId: provider.id,
            })
          }
        >
          confirm-edit
        </button>
        <button onClick={() => onOpenChange(false)}>close-edit</button>
      </div>
    ) : null,
}));

vi.mock("@/components/UsageScriptModal", () => ({
  default: ({ isOpen, provider, onSave, onClose }: any) =>
    isOpen ? (
      <div data-testid="usage-modal">
        <span data-testid="usage-provider">{provider?.id}</span>
        <button onClick={() => onSave("script-code")}>save-script</button>
        <button onClick={() => onClose()}>close-usage</button>
      </div>
    ) : null,
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({ isOpen, onConfirm, onCancel, pending }: any) =>
    isOpen ? (
      <div data-testid="confirm-dialog">
        <button disabled={pending} onClick={() => onConfirm()}>
          confirm-delete
        </button>
        <button onClick={() => onCancel()}>cancel-delete</button>
      </div>
    ) : null,
}));

vi.mock("@/components/AppSwitcher", () => ({
  AppSwitcher: ({ activeApp, onSwitch }: any) => (
    <div data-testid="app-switcher">
      <span>{activeApp}</span>
      <button onClick={() => onSwitch("claude")}>switch-claude</button>
      <button onClick={() => onSwitch("codex")}>switch-codex</button>
      <button onClick={() => onSwitch("openclaw")}>switch-openclaw</button>
    </div>
  ),
}));

vi.mock("@/components/UpdateBadge", () => ({
  UpdateBadge: ({ onClick }: any) => (
    <button onClick={onClick}>update-badge</button>
  ),
}));

vi.mock("@/components/mcp/McpPanel", () => ({
  default: ({ open, onOpenChange }: any) =>
    open ? (
      <div data-testid="mcp-panel">
        <button onClick={() => onOpenChange(false)}>close-mcp</button>
      </div>
    ) : (
      <button onClick={() => onOpenChange(true)}>open-mcp</button>
    ),
}));

const renderApp = (AppComponent: ComponentType) => {
  const client = new QueryClient();
  return render(
    <QueryClientProvider client={client}>
      <Suspense fallback={<div data-testid="loading">loading</div>}>
        <AppComponent />
      </Suspense>
    </QueryClientProvider>,
  );
};

describe("App integration with MSW", () => {
  beforeAll(() => {
    // Duplicated names come from common.copyName (CCS-237); the tests run in zh.
    i18n.addResource(
      "zh",
      "translation",
      "common.copyName",
      zh.common.copyName,
    );
  });

  beforeEach(() => {
    resetProviderState();
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
  });

  it("covers basic provider flows via real hooks", async () => {
    const { default: App } = await import("@/App");
    renderApp(App);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    fireEvent.click(screen.getByText("switch-codex"));
    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "codex-1",
      ),
    );

    fireEvent.click(screen.getByText("usage"));
    expect(screen.getByTestId("usage-modal")).toBeInTheDocument();
    fireEvent.click(screen.getByText("save-script"));
    fireEvent.click(screen.getByText("close-usage"));

    fireEvent.click(screen.getByText("create"));
    expect(screen.getByTestId("add-provider-dialog")).toBeInTheDocument();
    fireEvent.click(screen.getByText("confirm-add"));
    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toMatch(
        /New codex Provider/,
      ),
    );

    fireEvent.click(screen.getByText("edit"));
    expect(screen.getByTestId("edit-provider-dialog")).toBeInTheDocument();
    fireEvent.click(screen.getByText("confirm-edit"));
    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toMatch(
        /-edited/,
      ),
    );

    fireEvent.click(screen.getByText("switch"));
    fireEvent.click(screen.getByText("duplicate"));
    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toMatch(/ 副本/),
    );

    fireEvent.click(screen.getByText("open-website"));

    emitTauriEvent("provider-switched", {
      appType: "codex",
      providerId: "codex-2",
    });

    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(toastSuccessMock).toHaveBeenCalled();
  }, 20_000); // full App render + several MSW round-trips; ~5s on a loaded runner

  it("shows toast when auto sync fails in background", async () => {
    const { default: App } = await import("@/App");
    renderApp(App);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    expect(() => {
      emitTauriEvent("webdav-sync-status-updated", null);
    }).not.toThrow();
    expect(toastErrorMock).not.toHaveBeenCalled();

    emitTauriEvent("webdav-sync-status-updated", {
      source: "auto",
      status: "error",
      error: "network timeout",
    });

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalled();
    });

    toastErrorMock.mockReset();
    expect(() => {
      emitTauriEvent("s3-sync-status-updated", null);
    }).not.toThrow();
    expect(toastErrorMock).not.toHaveBeenCalled();

    emitTauriEvent("s3-sync-status-updated", {
      source: "auto",
      status: "error",
      error: "s3 timeout",
    });

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalled();
    });
  });

  it("duplicates openclaw providers with a generated key that avoids live-only ids", async () => {
    setProviders("openclaw", {
      deepseek: {
        id: "deepseek",
        name: "DeepSeek",
        settingsConfig: {
          baseUrl: "https://api.deepseek.com",
          apiKey: "test-key",
          api: "openai-completions",
          models: [],
        },
        category: "custom",
        sortIndex: 0,
        createdAt: Date.now(),
      },
    });
    setCurrentProviderId("openclaw", "deepseek");
    setLiveProviderIds("openclaw", ["deepseek-copy"]);

    const { default: App } = await import("@/App");
    renderApp(App);

    fireEvent.click(screen.getByText("switch-openclaw"));

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "deepseek",
      ),
    );

    fireEvent.click(screen.getByText("duplicate"));

    await waitFor(() => {
      const providerList = screen.getByTestId("provider-list").textContent;
      expect(providerList).toContain("deepseek-copy-2");
      expect(providerList).toContain("DeepSeek 副本");
    });

    expect(toastErrorMock).not.toHaveBeenCalledWith(
      expect.stringContaining("Provider key is required for openclaw"),
    );
  });

  it("shows toast when duplicate cannot load live provider ids", async () => {
    setProviders("openclaw", {
      deepseek: {
        id: "deepseek",
        name: "DeepSeek",
        settingsConfig: {
          baseUrl: "https://api.deepseek.com",
          apiKey: "test-key",
          api: "openai-completions",
          models: [],
        },
        category: "custom",
        sortIndex: 0,
        createdAt: Date.now(),
      },
    });
    setCurrentProviderId("openclaw", "deepseek");

    const liveIdsSpy = vi
      .spyOn(providersApi, "getOpenClawLiveProviderIds")
      .mockRejectedValueOnce(new Error("broken config"));

    const { default: App } = await import("@/App");
    renderApp(App);

    fireEvent.click(screen.getByText("switch-openclaw"));

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "deepseek",
      ),
    );

    fireEvent.click(screen.getByText("duplicate"));

    await waitFor(() => {
      expect(toastErrorMock).toHaveBeenCalledWith(
        expect.stringContaining("读取配置中的供应商标识失败"),
      );
    });

    expect(screen.getByTestId("provider-list").textContent).not.toContain(
      "deepseek-copy",
    );

    liveIdsSpy.mockRestore();
  });

  describe("provider confirm dialog failures (CCS-169)", () => {
    const seedOpenClaw = () => {
      setProviders("openclaw", {
        deepseek: {
          id: "deepseek",
          name: "DeepSeek",
          settingsConfig: {
            baseUrl: "https://api.deepseek.com",
            apiKey: "test-key",
            api: "openai-completions",
            models: [],
          },
          category: "custom",
          sortIndex: 0,
          createdAt: Date.now(),
        },
      });
      setCurrentProviderId("openclaw", "deepseek");
    };

    const openOpenClaw = async () => {
      const { default: App } = await import("@/App");
      renderApp(App);
      fireEvent.click(screen.getByText("switch-openclaw"));
      await waitFor(() =>
        expect(screen.getByTestId("provider-list").textContent).toContain(
          "deepseek",
        ),
      );
    };

    it("toasts the error and closes the dialog when remove-from-config rejects", async () => {
      seedOpenClaw();
      const removeSpy = vi
        .spyOn(providersApi, "removeFromLiveConfig")
        .mockRejectedValueOnce("malformed openclaw.json");

      await openOpenClaw();
      fireEvent.click(screen.getByText("remove-from-config"));
      fireEvent.click(screen.getByText("confirm-delete"));

      await waitFor(() =>
        expect(toastErrorMock).toHaveBeenCalledWith(
          expect.stringContaining("malformed openclaw.json"),
        ),
      );
      await waitFor(() =>
        expect(screen.queryByTestId("confirm-dialog")).not.toBeInTheDocument(),
      );
      expect(toastSuccessMock).not.toHaveBeenCalled();
      removeSpy.mockRestore();
    });

    it("still reports success when the refresh after removal rejects (CCS-169 follow-up)", async () => {
      seedOpenClaw();
      const removeSpy = vi
        .spyOn(providersApi, "removeFromLiveConfig")
        .mockResolvedValueOnce(true);
      const consoleSpy = vi
        .spyOn(console, "error")
        .mockImplementation(() => {});

      await openOpenClaw();
      invalidateFailure.next = new Error("refetch failed");
      fireEvent.click(screen.getByText("remove-from-config"));
      fireEvent.click(screen.getByText("confirm-delete"));

      await waitFor(() => expect(toastSuccessMock).toHaveBeenCalled());
      await waitFor(() =>
        expect(screen.queryByTestId("confirm-dialog")).not.toBeInTheDocument(),
      );
      expect(consoleSpy).toHaveBeenCalledWith(
        expect.stringContaining("Failed to refresh providers"),
        expect.any(Error),
      );
      expect(invalidateFailure.next).toBeNull();
      removeSpy.mockRestore();
      consoleSpy.mockRestore();
    });

    it("closes the dialog when delete rejects", async () => {
      seedOpenClaw();
      const deleteSpy = vi
        .spyOn(providersApi, "delete")
        .mockRejectedValueOnce("current provider mismatch");

      await openOpenClaw();
      fireEvent.click(screen.getByText("delete"));
      fireEvent.click(screen.getByText("confirm-delete"));

      await waitFor(() =>
        expect(screen.queryByTestId("confirm-dialog")).not.toBeInTheDocument(),
      );
      expect(toastErrorMock).toHaveBeenCalled();
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "deepseek",
      );
      deleteSpy.mockRestore();
    });

    it("disables confirm while the action is pending", async () => {
      seedOpenClaw();
      let resolveRemove: (value: boolean) => void = () => {};
      const removeSpy = vi
        .spyOn(providersApi, "removeFromLiveConfig")
        .mockImplementation(
          () =>
            new Promise<boolean>((resolve) => {
              resolveRemove = resolve;
            }),
        );

      await openOpenClaw();
      fireEvent.click(screen.getByText("remove-from-config"));
      fireEvent.click(screen.getByText("confirm-delete"));

      await waitFor(() =>
        expect(screen.getByText("confirm-delete")).toBeDisabled(),
      );
      fireEvent.click(screen.getByText("confirm-delete"));
      expect(removeSpy).toHaveBeenCalledTimes(1);

      resolveRemove(true);
      await waitFor(() =>
        expect(screen.queryByTestId("confirm-dialog")).not.toBeInTheDocument(),
      );
      removeSpy.mockRestore();
    });
  });
});
