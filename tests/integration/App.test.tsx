import { Suspense, type ComponentType } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor, fireEvent } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, it, expect, beforeAll, beforeEach, vi } from "vitest";
import { providersApi } from "@/lib/api/providers";
import { FAILOVER_TOAST_DURATION_MS } from "@/hooks/useFailoverNotifications";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";
import {
  resetProviderState,
  setCurrentProviderId,
  setLiveProviderIds,
  setProviders,
} from "../msw/state";
import { emitTauriEvent } from "../msw/tauriMocks";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastWarningMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
  },
}));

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
    loadError,
    onRetry,
  }: any) => (
    <div>
      {loadError ? (
        <div data-testid="load-error">{String(loadError)}</div>
      ) : null}
      <button onClick={() => onRetry?.()}>retry-load</button>
      <div data-testid="provider-list">{JSON.stringify(providers)}</div>
      <div data-testid="current-provider">{currentProviderId}</div>
      <button onClick={() => onSwitch(providers[currentProviderId])}>
        switch
      </button>
      <button onClick={() => onEdit(providers[currentProviderId])}>edit</button>
      <button onClick={() => onDelete(providers[currentProviderId])}>
        delete
      </button>
      <button
        onClick={() => onRemoveFromConfig?.(providers[currentProviderId])}
      >
        remove-from-config
      </button>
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
  ConfirmDialog: ({ isOpen, onConfirm, onCancel }: any) =>
    isOpen ? (
      <div data-testid="confirm-dialog">
        <button onClick={() => onConfirm()}>confirm-delete</button>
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

const promptPanelOpenImportMock = vi.fn();
const promptPanelOpenAddMock = vi.fn();

vi.mock("@/components/prompts/PromptPanel", async () => {
  const React = await import("react");
  return {
    default: React.forwardRef((_props: unknown, ref) => {
      React.useImperativeHandle(ref, () => ({
        openAdd: promptPanelOpenAddMock,
        openImport: promptPanelOpenImportMock,
      }));
      return <div data-testid="prompt-panel" />;
    }),
  };
});

const renderApp = (AppComponent: ComponentType) => {
  const client = createTestQueryClient();
  return render(
    <QueryClientProvider client={client}>
      <Suspense fallback={<div data-testid="loading">loading</div>}>
        <AppComponent />
      </Suspense>
    </QueryClientProvider>,
  );
};

describe("App integration with MSW", () => {
  // The first dynamic import of App transforms the whole module graph, which
  // can take several seconds on a loaded machine. Warm it up outside the
  // per-test timeout so the first test is not billed for it.
  beforeAll(async () => {
    await import("@/App");
  }, 60_000);

  beforeEach(() => {
    resetProviderState();
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    toastWarningMock.mockReset();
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
      expect(screen.getByTestId("provider-list").textContent).toMatch(/copy/),
    );

    fireEvent.click(screen.getByText("open-website"));

    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(toastSuccessMock).toHaveBeenCalled();
  });

  // Since the provider list stopped polling, App's single
  // useProviderEventBridge() subscription is the only way a backend switch
  // (tray click, auto-failover, profile apply) reaches the visible list.
  it("refreshes the visible provider list on backend provider-switched events", async () => {
    const { default: App } = await import("@/App");
    renderApp(App);

    fireEvent.click(screen.getByText("switch-codex"));
    await waitFor(() =>
      expect(screen.getByTestId("current-provider").textContent).toBe(
        "codex-1",
      ),
    );

    // Tray click: the backend switched behind the UI's back.
    setCurrentProviderId("codex", "codex-2");
    emitTauriEvent("provider-switched", {
      appType: "codex",
      providerId: "codex-2",
    });

    await waitFor(() =>
      expect(screen.getByTestId("current-provider").textContent).toBe(
        "codex-2",
      ),
    );
    // A user-initiated switch stays silent.
    expect(toastWarningMock).not.toHaveBeenCalled();

    // Auto-failover moves codex back: the list follows and a warning shows.
    setCurrentProviderId("codex", "codex-1");
    emitTauriEvent("provider-switched", {
      appType: "codex",
      providerId: "codex-1",
      providerName: "Codex Default",
      previousProviderId: "codex-2",
      source: "failover",
    });

    await waitFor(() =>
      expect(screen.getByTestId("current-provider").textContent).toBe(
        "codex-1",
      ),
    );
    expect(toastWarningMock).toHaveBeenCalledTimes(1);
    expect(toastWarningMock).toHaveBeenCalledWith(expect.any(String), {
      id: "failover-codex",
      duration: FAILOVER_TOAST_DURATION_MS,
    });
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("refetches proxy status on a backend proxy-flags-changed event", async () => {
    let proxyStatusCalls = 0;
    server.use(
      // Count, then fall through to the default handler.
      http.post("http://tauri.local/get_proxy_status", () => {
        proxyStatusCalls += 1;
      }),
    );

    const { default: App } = await import("@/App");
    renderApp(App);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );
    await waitFor(() => expect(proxyStatusCalls).toBeGreaterThan(0));
    const callsBefore = proxyStatusCalls;

    // Tray provider click turned auto-failover off for claude.
    emitTauriEvent("proxy-flags-changed", {
      appType: "claude",
      proxyEnabled: true,
      autoFailoverEnabled: false,
      providerId: "claude-2",
    });

    await waitFor(() => expect(proxyStatusCalls).toBeGreaterThan(callsBefore));
  });

  it("prompts header Import Existing button calls openImport", async () => {
    const { default: App } = await import("@/App");
    renderApp(App);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    fireEvent.click(screen.getByTitle("prompts.manage"));
    await screen.findByTestId("prompt-panel");

    try {
      fireEvent.click(screen.getByText("prompts.import"));
      expect(promptPanelOpenImportMock).toHaveBeenCalledTimes(1);
      expect(promptPanelOpenAddMock).not.toHaveBeenCalled();

      fireEvent.click(screen.getByText("prompts.add"));
      expect(promptPanelOpenAddMock).toHaveBeenCalledTimes(1);
    } finally {
      // App persists the last view; later tests expect the providers view.
      localStorage.removeItem("cc-switch-last-view");
    }
  });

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
      expect(providerList).toContain("DeepSeek copy");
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

  it("passes load error to ProviderList when get_providers fails", async () => {
    let getProvidersCalls = 0;
    let failGetProviders = true;
    server.use(
      http.post("http://tauri.local/get_providers", async ({ request }) => {
        getProvidersCalls += 1;
        if (failGetProviders) {
          return HttpResponse.text("database is locked", { status: 500 });
        }
        const { app } = (await request.json()) as { app: string };
        return HttpResponse.json(
          app === "claude"
            ? {
                "claude-1": {
                  id: "claude-1",
                  name: "Claude Recovered",
                  settingsConfig: {},
                  category: "custom",
                  sortIndex: 0,
                },
              }
            : {},
        );
      }),
    );

    const { default: App } = await import("@/App");
    renderApp(App);

    await waitFor(() =>
      expect(screen.getByTestId("load-error").textContent).toContain(
        "database is locked",
      ),
    );
    expect(screen.getByTestId("provider-list").textContent).toBe("{}");

    // Retry re-invokes get_providers and clears the error once it succeeds.
    failGetProviders = false;
    const callsBeforeRetry = getProvidersCalls;
    fireEvent.click(screen.getByText("retry-load"));

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "Claude Recovered",
      ),
    );
    expect(getProvidersCalls).toBeGreaterThan(callsBeforeRetry);
    expect(screen.queryByTestId("load-error")).not.toBeInTheDocument();
  });

  const seedOpenClawProvider = () => {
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
    setLiveProviderIds("openclaw", ["deepseek"]);
  };

  const openRemoveDialogForOpenClaw = async () => {
    const { default: App } = await import("@/App");
    renderApp(App);

    fireEvent.click(screen.getByText("switch-openclaw"));
    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "deepseek",
      ),
    );

    fireEvent.click(screen.getByText("remove-from-config"));
    expect(screen.getByTestId("confirm-dialog")).toBeInTheDocument();
  };

  it("remove-from-config success shows toast and closes dialog", async () => {
    seedOpenClawProvider();
    await openRemoveDialogForOpenClaw();

    fireEvent.click(screen.getByText("confirm-delete"));

    await waitFor(() =>
      expect(screen.queryByTestId("confirm-dialog")).not.toBeInTheDocument(),
    );
    expect(toastSuccessMock).toHaveBeenCalledWith(
      expect.stringContaining("已从配置移除"),
      { closeButton: true },
    );
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("remove-from-config failure shows error toast and closes dialog", async () => {
    seedOpenClawProvider();
    server.use(
      http.post("http://tauri.local/remove_provider_from_live_config", () =>
        HttpResponse.text("openclaw.json is read-only", { status: 500 }),
      ),
    );
    await openRemoveDialogForOpenClaw();

    fireEvent.click(screen.getByText("confirm-delete"));

    await waitFor(() =>
      expect(toastErrorMock).toHaveBeenCalledWith(
        expect.stringContaining("openclaw.json is read-only"),
      ),
    );
    expect(toastErrorMock.mock.calls[0][0]).toContain("从配置移除失败");
    await waitFor(() =>
      expect(screen.queryByTestId("confirm-dialog")).not.toBeInTheDocument(),
    );
    expect(toastSuccessMock).not.toHaveBeenCalledWith(
      expect.stringContaining("已从配置移除"),
      expect.anything(),
    );
    // The provider itself stays in the list.
    expect(screen.getByTestId("provider-list").textContent).toContain(
      "deepseek",
    );
  });

  it("delete failure closes dialog", async () => {
    const consoleErrorSpy = vi
      .spyOn(console, "error")
      .mockImplementation(() => undefined);
    server.use(
      http.post("http://tauri.local/delete_provider", () =>
        HttpResponse.text("database is locked", { status: 500 }),
      ),
    );

    const { default: App } = await import("@/App");
    renderApp(App);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    fireEvent.click(screen.getByText("delete"));
    expect(screen.getByTestId("confirm-dialog")).toBeInTheDocument();
    fireEvent.click(screen.getByText("confirm-delete"));

    await waitFor(() =>
      expect(screen.queryByTestId("confirm-dialog")).not.toBeInTheDocument(),
    );
    // The mutation reports the failure itself (exactly once).
    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    expect(toastErrorMock.mock.calls[0][0]).toContain("database is locked");
    expect(screen.getByTestId("provider-list").textContent).toContain(
      "claude-1",
    );
    consoleErrorSpy.mockRestore();
  });

  it("double confirm only calls backend once", async () => {
    let deleteCalls = 0;
    server.use(
      http.post("http://tauri.local/delete_provider", async () => {
        deleteCalls += 1;
        await new Promise((resolve) => setTimeout(resolve, 20));
        return HttpResponse.json(true);
      }),
    );

    const { default: App } = await import("@/App");
    renderApp(App);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    fireEvent.click(screen.getByText("delete"));
    const confirmButton = screen.getByText("confirm-delete");
    fireEvent.click(confirmButton);
    fireEvent.click(confirmButton);

    await waitFor(() =>
      expect(screen.queryByTestId("confirm-dialog")).not.toBeInTheDocument(),
    );
    await waitFor(() => expect(toastSuccessMock).toHaveBeenCalled());
    expect(deleteCalls).toBe(1);
  });
});
