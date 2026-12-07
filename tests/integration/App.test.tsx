import { Suspense, type ComponentType } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  render,
  screen,
  waitFor,
  fireEvent,
} from "@testing-library/react";
import { describe, it, expect, beforeEach, vi } from "vitest";
import { delay, http, HttpResponse } from "msw";
import { providersApi } from "@/lib/api/providers";
import {
  resetProviderState,
  setCurrentProviderId,
  setLiveProviderIds,
  setProviders,
  setSettings,
} from "../msw/state";
import { server } from "../msw/server";
import { emitTauriEvent } from "../msw/tauriMocks";

const TAURI_ENDPOINT = "http://tauri.local";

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
  }: any) => (
    <div>
      <div data-testid="provider-list">{JSON.stringify(providers)}</div>
      <div data-testid="current-provider">{currentProviderId}</div>
      <button onClick={() => onSwitch(providers[currentProviderId])}>
        switch
      </button>
      <button onClick={() => onEdit(providers[currentProviderId])}>edit</button>
      <button onClick={() => onDelete(providers[currentProviderId])}>
        delete
      </button>
      <button onClick={() => onRemoveFromConfig?.(Object.values(providers)[0])}>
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

vi.mock("@/components/settings/SettingsPage", () => ({
  SettingsPage: ({ defaultTab }: any) => (
    <div data-testid="settings-page">{defaultTab}</div>
  ),
}));

const VIEW_STORAGE_KEY = "cc-switch-last-view";
const APP_STORAGE_KEY = "cc-switch-last-app";

const renderApp = (
  AppComponent: ComponentType,
  client: QueryClient = new QueryClient(),
) => {
  return render(
    <QueryClientProvider client={client}>
      <Suspense fallback={<div data-testid="loading">loading</div>}>
        <AppComponent />
      </Suspense>
    </QueryClientProvider>,
  );
};

describe("App integration with MSW", () => {
  beforeEach(() => {
    resetProviderState();
    localStorage.removeItem(VIEW_STORAGE_KEY);
    localStorage.removeItem(APP_STORAGE_KEY);
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    toastWarningMock.mockReset();
  });

  it("restores a lazily loaded view from localStorage on first paint", async () => {
    localStorage.setItem(VIEW_STORAGE_KEY, "settings");

    const { default: App } = await import("@/App");
    renderApp(App);

    expect(await screen.findByTestId("settings-page")).toHaveTextContent(
      "general",
    );
    expect(screen.queryByTestId("provider-list")).toBeNull();
  });

  it.each(["agents", "universal"])(
    "opens the providers view for the removed persisted %s view",
    async (view) => {
      localStorage.setItem(VIEW_STORAGE_KEY, view);

      const { default: App } = await import("@/App");
      renderApp(App);

      await waitFor(() =>
        expect(screen.getByTestId("provider-list").textContent).toContain(
          "claude-1",
        ),
      );
      expect(screen.getByTestId("app-switcher")).toBeInTheDocument();
      expect(localStorage.getItem(VIEW_STORAGE_KEY)).toBe("providers");
    },
  );

  it("loads a lazy view when navigating away from providers", async () => {
    const { default: App } = await import("@/App");
    renderApp(App);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );
    expect(screen.queryByTestId("settings-page")).toBeNull();

    fireEvent.click(screen.getByTitle("common.settings"));

    expect(await screen.findByTestId("settings-page")).toBeInTheDocument();
    expect(localStorage.getItem(VIEW_STORAGE_KEY)).toBe("settings");
  });

  it("handles keyboard shortcuts for apps, adding providers, settings and back", async () => {
    setSettings({ firstRunNoticeConfirmed: true });
    const { default: App } = await import("@/App");
    renderApp(App);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    fireEvent.keyDown(window, { key: "3", ctrlKey: true });
    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "codex-1",
      ),
    );
    expect(screen.getByTestId("app-switcher")).toHaveTextContent("codex");
    expect(localStorage.getItem(APP_STORAGE_KEY)).toBe("codex");

    fireEvent.keyDown(window, { key: "n", metaKey: true });
    expect(screen.getByTestId("add-provider-dialog")).toBeInTheDocument();
    fireEvent.click(screen.getByText("close-add"));

    fireEvent.keyDown(window, { key: ",", ctrlKey: true });
    expect(await screen.findByTestId("settings-page")).toBeInTheDocument();

    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    expect(screen.queryByTestId("add-provider-dialog")).toBeNull();

    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() =>
      expect(screen.getByTestId("provider-list")).toBeInTheDocument(),
    );
    expect(screen.queryByTestId("settings-page")).toBeNull();
  });

  it("ignores app shortcuts while a modal dialog is open", async () => {
    const { default: App } = await import("@/App");
    renderApp(App);

    // The first-run notice (a Radix dialog) is open with the default test settings.
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    fireEvent.keyDown(window, { key: "3", ctrlKey: true });
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });

    expect(screen.getByTestId("app-switcher")).toHaveTextContent("claude");
    expect(localStorage.getItem(APP_STORAGE_KEY)).toBeNull();
    expect(screen.queryByTestId("add-provider-dialog")).toBeNull();
  });

  it("ignores app shortcuts while an App-owned provider panel is open", async () => {
    setSettings({ firstRunNoticeConfirmed: true });
    const { default: App } = await import("@/App");
    renderApp(App);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    // The panel itself may leave the body unlocked (e.g. after a nested panel
    // closed); App state alone must block switching the app underneath it.
    fireEvent.click(screen.getByText("edit"));
    expect(screen.getByTestId("edit-provider-dialog")).toBeInTheDocument();
    expect(document.body.style.overflow).toBe("");

    fireEvent.keyDown(window, { key: "3", ctrlKey: true });
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });

    expect(screen.getByTestId("app-switcher")).toHaveTextContent("claude");
    expect(localStorage.getItem(APP_STORAGE_KEY)).toBeNull();
    expect(screen.queryByTestId("add-provider-dialog")).toBeNull();

    fireEvent.click(screen.getByText("close-edit"));
    fireEvent.keyDown(window, { key: "3", ctrlKey: true });
    await waitFor(() =>
      expect(screen.getByTestId("app-switcher")).toHaveTextContent("codex"),
    );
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

    emitTauriEvent("provider-switched", {
      appType: "codex",
      providerId: "codex-2",
    });

    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(toastSuccessMock).toHaveBeenCalled();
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

  it("warns once per auto sync conflict episode", async () => {
    const { default: App } = await import("@/App");
    renderApp(App);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    for (const [event, key] of [
      [
        "webdav-sync-status-updated",
        "settings.webdavSync.autoSyncConflictToast",
      ],
      ["s3-sync-status-updated", "settings.s3Sync.autoSyncConflictToast"],
    ] as const) {
      toastWarningMock.mockReset();
      toastErrorMock.mockReset();

      emitTauriEvent(event, {
        source: "auto",
        status: "conflict",
        error: "remote diverged",
        deviceName: "Laptop",
        firstOccurrence: true,
      });
      await waitFor(() => {
        expect(toastWarningMock).toHaveBeenCalledWith(key);
      });

      expect(toastErrorMock).not.toHaveBeenCalled();

      emitTauriEvent(event, {
        source: "auto",
        status: "conflict",
        error: "remote diverged",
        deviceName: "Laptop",
        firstOccurrence: false,
      });
      // A later plain error acts as a barrier: once its toast shows up, the
      // repeated conflict event has been handled too.
      toastErrorMock.mockReset();
      emitTauriEvent(event, {
        source: "auto",
        status: "error",
        error: "network timeout",
      });
      await waitFor(() => {
        expect(toastErrorMock).toHaveBeenCalled();
      });
      expect(toastWarningMock).toHaveBeenCalledTimes(1);
    }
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

  it("closes the confirm dialog and toasts once when delete fails", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/delete_provider`, () =>
        HttpResponse.text("boom", { status: 500 }),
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
      expect(screen.queryByTestId("confirm-dialog")).toBeNull(),
    );
    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastErrorMock).toHaveBeenCalledWith(
      expect.stringContaining("boom"),
    );
    expect(screen.getByTestId("provider-list").textContent).toContain(
      "claude-1",
    );
  });

  it("closes the confirm dialog and shows an error when remove from config fails", async () => {
    setProviders("openclaw", {
      "oc-1": {
        id: "oc-1",
        name: "OpenClaw One",
        settingsConfig: {
          baseUrl: "https://api.example.com",
          apiKey: "test-key",
          api: "openai-completions",
          models: [],
        },
        category: "custom",
        sortIndex: 0,
        createdAt: Date.now(),
      },
    });

    const { default: App } = await import("@/App");
    renderApp(App);

    fireEvent.click(screen.getByText("switch-openclaw"));
    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain("oc-1"),
    );

    server.use(
      http.post(`${TAURI_ENDPOINT}/remove_provider_from_live_config`, () =>
        HttpResponse.text("locked", { status: 500 }),
      ),
    );

    fireEvent.click(screen.getByText("remove-from-config"));
    expect(screen.getByTestId("confirm-dialog")).toBeInTheDocument();
    fireEvent.click(screen.getByText("confirm-delete"));

    await waitFor(() =>
      expect(screen.queryByTestId("confirm-dialog")).toBeNull(),
    );
    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(toastErrorMock).toHaveBeenCalledWith(
      expect.stringContaining("locked"),
    );
    expect(toastSuccessMock).not.toHaveBeenCalledWith(
      expect.stringContaining("已从配置移除"),
      expect.anything(),
    );
  });

  it("issues a single backend call when confirm is clicked repeatedly", async () => {
    let deleteCalls = 0;
    let releaseDelete: () => void = () => {};
    const deleteGate = new Promise<void>((resolve) => {
      releaseDelete = resolve;
    });
    server.use(
      http.post(`${TAURI_ENDPOINT}/delete_provider`, async () => {
        deleteCalls += 1;
        await deleteGate;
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
    fireEvent.click(screen.getByText("confirm-delete"));
    fireEvent.click(screen.getByText("confirm-delete"));
    fireEvent.click(screen.getByText("confirm-delete"));

    await waitFor(() => expect(deleteCalls).toBe(1));
    releaseDelete();

    await waitFor(() =>
      expect(screen.queryByTestId("confirm-dialog")).toBeNull(),
    );
    expect(deleteCalls).toBe(1);
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  const createNoRetryClient = () =>
    new QueryClient({ defaultOptions: { queries: { retry: false } } });

  it("shows an error panel with retry when the provider list fails to load", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_providers`, () =>
        HttpResponse.text("db locked", { status: 500 }),
      ),
    );

    const { default: App } = await import("@/App");
    renderApp(App, createNoRetryClient());

    expect(await screen.findByText("provider.loadFailed")).toBeInTheDocument();
    expect(screen.getByText("db locked")).toBeInTheDocument();
    expect(screen.queryByTestId("provider-list")).toBeNull();

    server.resetHandlers();
    fireEvent.click(screen.getByText("common.retry"));

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );
    expect(screen.queryByText("provider.loadFailed")).toBeNull();
  });

  it("keeps showing loaded providers when a background refetch fails", async () => {
    const client = createNoRetryClient();
    const { default: App } = await import("@/App");
    renderApp(App, client);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    let failedCalls = 0;
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_providers`, () => {
        failedCalls += 1;
        return HttpResponse.text("db locked", { status: 500 });
      }),
    );

    emitTauriEvent("provider-switched", { appType: "claude" });

    await waitFor(() => expect(failedCalls).toBeGreaterThan(0));
    await waitFor(() =>
      expect(client.getQueryState(["providers", "claude"])?.status).toBe(
        "error",
      ),
    );

    expect(screen.getByTestId("provider-list").textContent).toContain(
      "claude-1",
    );
    expect(screen.queryByText("provider.loadFailed")).toBeNull();
  });

  it("keeps the error panel while refetching a failed app instead of the previous app's providers", async () => {
    const client = createNoRetryClient();
    const { default: App } = await import("@/App");
    renderApp(App, client);

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );

    server.use(
      http.post(`${TAURI_ENDPOINT}/get_providers`, async ({ request }) => {
        const { app } = (await request.clone().json()) as { app?: string };
        if (app !== "codex") return undefined;
        await delay(300);
        return HttpResponse.text("db locked", { status: 500 });
      }),
    );

    fireEvent.click(screen.getByText("switch-codex"));
    expect(await screen.findByText("provider.loadFailed")).toBeInTheDocument();

    const expectPanelWhileRefetching = async () => {
      await waitFor(() =>
        expect(screen.getByText("common.retry")).toBeDisabled(),
      );
      expect(client.getQueryState(["providers", "codex"])?.status).toBe(
        "pending",
      );
      expect(screen.queryByTestId("provider-list")).toBeNull();
      expect(screen.getByText("provider.loadFailed")).toBeInTheDocument();
      expect(screen.getByText("db locked")).toBeInTheDocument();

      await waitFor(() =>
        expect(client.getQueryState(["providers", "codex"])?.status).toBe(
          "error",
        ),
      );
      await waitFor(() =>
        expect(screen.getByText("common.retry")).not.toBeDisabled(),
      );
      expect(screen.queryByTestId("provider-list")).toBeNull();
    };

    // Manual retry
    fireEvent.click(screen.getByText("common.retry"));
    await expectPanelWhileRefetching();

    // Background refetch (e.g. the 10 s interval while the proxy is running)
    act(() => {
      void client.invalidateQueries({ queryKey: ["providers", "codex"] });
    });
    await expectPanelWhileRefetching();

    server.resetHandlers();
    fireEvent.click(screen.getByText("common.retry"));

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "codex-1",
      ),
    );
    expect(screen.getByTestId("provider-list").textContent).not.toContain(
      "claude-1",
    );
    expect(screen.queryByText("provider.loadFailed")).toBeNull();
  });

  it("still renders the provider list when the current provider lookup fails", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_current_provider`, () =>
        HttpResponse.text("no current", { status: 500 }),
      ),
    );

    const { default: App } = await import("@/App");
    renderApp(App, createNoRetryClient());

    await waitFor(() =>
      expect(screen.getByTestId("provider-list").textContent).toContain(
        "claude-1",
      ),
    );
    expect(screen.getByTestId("current-provider").textContent).toBe("");
    expect(screen.queryByText("provider.loadFailed")).toBeNull();
  });
});
