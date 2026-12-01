import {
  act,
  render,
  screen,
  fireEvent,
  waitFor,
} from "@testing-library/react";
import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import "@testing-library/jest-dom";
import {
  createContext,
  useContext,
  useState,
  type ComponentProps,
} from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { SettingsPage } from "@/components/settings/SettingsPage";
import { http, HttpResponse } from "msw";
import { server } from "../msw/server";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

const tMock = vi.fn((key: string) => key);
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: tMock,
    i18n: { language: "en", resolvedLanguage: "en" },
  }),
}));

vi.mock("@/hooks/useProxyStatus", () => ({
  useProxyStatus: () => ({
    status: null,
    isLoading: false,
    isRunning: false,
    isTakeoverActive: false,
    startWithTakeover: vi.fn(),
    stopWithRestore: vi.fn(),
    switchProxyProvider: vi.fn(),
    checkRunning: vi.fn(),
    checkTakeoverActive: vi.fn(),
    isStarting: false,
    isStopping: false,
    isPending: false,
  }),
}));

interface SettingsMock {
  settings: any;
  isLoading: boolean;
  isSaving: boolean;
  isPortable: boolean;
  appConfigDir?: string;
  resolvedDirs: Record<string, string>;
  requiresRestart: boolean;
  updateSettings: ReturnType<typeof vi.fn>;
  updateDirectory: ReturnType<typeof vi.fn>;
  updateAppConfigDir: ReturnType<typeof vi.fn>;
  browseDirectory: ReturnType<typeof vi.fn>;
  browseAppConfigDir: ReturnType<typeof vi.fn>;
  resetDirectory: ReturnType<typeof vi.fn>;
  resetAppConfigDir: ReturnType<typeof vi.fn>;
  saveSettings: ReturnType<typeof vi.fn>;
  autoSaveSettings: ReturnType<typeof vi.fn>;
  resetSettings: ReturnType<typeof vi.fn>;
  acknowledgeRestart: ReturnType<typeof vi.fn>;
}

const createSettingsMock = (overrides: Partial<SettingsMock> = {}) => {
  const base: SettingsMock = {
    settings: {
      showInTray: true,
      minimizeToTrayOnClose: true,
      enableClaudePluginIntegration: false,
      language: "zh",
      claudeConfigDir: "/claude",
      codexConfigDir: "/codex",
    },
    isLoading: false,
    isSaving: false,
    isPortable: false,
    appConfigDir: "/app-config",
    resolvedDirs: {
      claude: "/claude",
      codex: "/codex",
    },
    requiresRestart: false,
    updateSettings: vi.fn(),
    updateDirectory: vi.fn(),
    updateAppConfigDir: vi.fn(),
    browseDirectory: vi.fn(),
    browseAppConfigDir: vi.fn(),
    resetDirectory: vi.fn(),
    resetAppConfigDir: vi.fn(),
    saveSettings: vi.fn().mockResolvedValue({ requiresRestart: false }),
    autoSaveSettings: vi.fn().mockResolvedValue({ requiresRestart: false }),
    resetSettings: vi.fn(),
    acknowledgeRestart: vi.fn(),
  };

  return { ...base, ...overrides };
};

interface ImportExportMock {
  selectedFile: string;
  status: string;
  errorMessage: string | null;
  backupId: string | null;
  isImporting: boolean;
  selectImportFile: ReturnType<typeof vi.fn>;
  importConfig: ReturnType<typeof vi.fn>;
  exportConfig: ReturnType<typeof vi.fn>;
  clearSelection: ReturnType<typeof vi.fn>;
  resetStatus: ReturnType<typeof vi.fn>;
}

const createImportExportMock = (overrides: Partial<ImportExportMock> = {}) => {
  const base: ImportExportMock = {
    selectedFile: "",
    status: "idle",
    errorMessage: null,
    backupId: null,
    isImporting: false,
    selectImportFile: vi.fn(),
    importConfig: vi.fn(),
    exportConfig: vi.fn(),
    clearSelection: vi.fn(),
    resetStatus: vi.fn(),
  };

  return { ...base, ...overrides };
};

let settingsMock = createSettingsMock();
let importExportMock = createImportExportMock();
const useImportExportSpy = vi.fn();
let lastUseImportExportOptions: Record<string, unknown> | undefined;

vi.mock("@/hooks/useSettings", () => ({
  useSettings: () => settingsMock,
}));

vi.mock("@/hooks/useImportExport", () => ({
  useImportExport: (options?: Record<string, unknown>) =>
    useImportExportSpy(options),
}));

vi.mock("@/lib/api", () => ({
  settingsApi: {
    restart: vi.fn().mockResolvedValue(true),
  },
}));

const TabsContext = createContext<{
  value: string;
  onValueChange?: (value: string) => void;
}>({
  value: "general",
});

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: any) =>
    open ? <div data-testid="dialog-root">{children}</div> : null,
  DialogContent: ({ children }: any) => <div>{children}</div>,
  DialogHeader: ({ children }: any) => <div>{children}</div>,
  DialogFooter: ({ children }: any) => <div>{children}</div>,
  DialogTitle: ({ children }: any) => <h2>{children}</h2>,
  DialogDescription: ({ children }: any) => <div>{children}</div>,
}));

vi.mock("@/components/ui/tabs", () => {
  return {
    Tabs: function MockTabs({
      value,
      defaultValue,
      onValueChange,
      children,
    }: any) {
      // uncontrolled tabs (e.g. the per-app failover tabs) use defaultValue
      const [local, setLocal] = useState(defaultValue);
      const current = value ?? local;
      const change = (next: string) => {
        setLocal(next);
        onValueChange?.(next);
      };
      return (
        <TabsContext.Provider value={{ value: current, onValueChange: change }}>
          <div data-testid="tabs">{children}</div>
        </TabsContext.Provider>
      );
    },
    TabsList: ({ children }: any) => <div>{children}</div>,
    TabsTrigger: ({ value, children }: any) => {
      const ctx = useContext(TabsContext);
      return (
        <button type="button" onClick={() => ctx.onValueChange?.(value)}>
          {children}
        </button>
      );
    },
    TabsContent: ({ value, children }: any) => {
      const ctx = useContext(TabsContext);
      if (ctx.value !== value) return null;
      return <div data-testid={`tab-${value}`}>{children}</div>;
    },
  };
});

vi.mock("@/components/settings/LanguageSettings", () => ({
  LanguageSettings: ({ value, onChange }: any) => (
    <div>
      <span>language:{value}</span>
      <button onClick={() => onChange("en")}>change-language</button>
    </div>
  ),
}));

vi.mock("@/components/settings/ThemeSettings", () => ({
  ThemeSettings: () => <div>theme-settings</div>,
}));

vi.mock("@/components/settings/WindowSettings", () => ({
  WindowSettings: ({ onChange }: any) => (
    <button onClick={() => onChange({ minimizeToTrayOnClose: false })}>
      window-settings
    </button>
  ),
}));

vi.mock("@/components/settings/DirectorySettings", () => ({
  DirectorySettings: ({
    onBrowseDirectory,
    onResetDirectory,
    onDirectoryChange,
    onBrowseAppConfig,
    onResetAppConfig,
    onAppConfigChange,
  }: any) => (
    <div>
      <button onClick={() => onBrowseDirectory("claude")}>
        browse-directory
      </button>
      <button onClick={() => onResetDirectory("claude")}>
        reset-directory
      </button>
      <button onClick={() => onDirectoryChange("codex", "/new/path")}>
        change-directory
      </button>
      <button onClick={() => onBrowseAppConfig()}>browse-app-config</button>
      <button onClick={() => onResetAppConfig()}>reset-app-config</button>
      <button onClick={() => onAppConfigChange("/app/new")}>
        change-app-config
      </button>
    </div>
  ),
}));

vi.mock("@/components/settings/AboutSection", () => ({
  AboutSection: ({ isPortable }: any) => <div>about:{String(isPortable)}</div>,
}));

vi.mock("@/components/settings/WebdavSyncSection", () => ({
  WebdavSyncSection: ({ config }: any) => (
    <div>webdav-sync-section:{config?.baseUrl ?? "none"}</div>
  ),
}));

let settingsApi: any;

const renderSettingsPage = (
  props?: Partial<ComponentProps<typeof SettingsPage>>,
) => {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
    },
  });
  return render(
    <QueryClientProvider client={client}>
      <SettingsPage open={true} onOpenChange={vi.fn()} {...props} />
    </QueryClientProvider>,
  );
};

describe("SettingsPage Component", () => {
  beforeEach(async () => {
    tMock.mockImplementation((key: string) => key);
    settingsMock = createSettingsMock();
    importExportMock = createImportExportMock();
    useImportExportSpy.mockReset();
    useImportExportSpy.mockImplementation(
      (options?: Record<string, unknown>) => {
        lastUseImportExportOptions = options;
        return importExportMock;
      },
    );
    lastUseImportExportOptions = undefined;
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    settingsApi = (await import("@/lib/api")).settingsApi;
    settingsApi.restart.mockClear();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("should not render form content when loading", () => {
    settingsMock = createSettingsMock({ settings: null, isLoading: true });

    renderSettingsPage();

    expect(screen.queryByText("language:zh")).not.toBeInTheDocument();
    // 加载状态下显示 spinner 而不是表单内容
    expect(document.querySelector(".animate-spin")).toBeInTheDocument();
  });

  it("should reset import/export status when dialog transitions to open", () => {
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false },
      },
    });
    const { rerender } = render(
      <QueryClientProvider client={client}>
        <SettingsPage open={false} onOpenChange={vi.fn()} />
      </QueryClientProvider>,
    );

    importExportMock.resetStatus.mockClear();

    rerender(
      <QueryClientProvider client={client}>
        <SettingsPage open={true} onOpenChange={vi.fn()} />
      </QueryClientProvider>,
    );

    expect(importExportMock.resetStatus).toHaveBeenCalledTimes(1);
  });

  it("should render general and advanced tabs and trigger child callbacks", () => {
    const onOpenChange = vi.fn();
    // 设置 selectedFile 后，按钮显示 settings.import（可执行导入）
    importExportMock = createImportExportMock({
      selectedFile: "/tmp/config.json",
    });

    renderSettingsPage({ onOpenChange });

    expect(screen.getByText("language:zh")).toBeInTheDocument();
    expect(screen.getByText("theme-settings")).toBeInTheDocument();

    fireEvent.click(screen.getByText("change-language"));
    expect(settingsMock.updateSettings).toHaveBeenCalledWith({
      language: "en",
    });

    fireEvent.click(screen.getByText("window-settings"));
    expect(settingsMock.updateSettings).toHaveBeenCalledWith({
      minimizeToTrayOnClose: false,
    });

    fireEvent.click(screen.getByText("settings.tabAdvanced"));
    fireEvent.click(screen.getByText("settings.advanced.cloudSync.title"));
    expect(screen.getByText("webdav-sync-section:none")).toBeInTheDocument();
    fireEvent.click(screen.getByText("settings.advanced.data.title"));

    // 有文件时，点击导入按钮执行 importConfig
    fireEvent.click(screen.getByRole("button", { name: /settings\.import/ }));
    expect(importExportMock.importConfig).toHaveBeenCalled();

    fireEvent.click(
      screen.getByRole("button", { name: "settings.exportConfig" }),
    );
    expect(importExportMock.exportConfig).toHaveBeenCalled();

    // 清除选择按钮
    fireEvent.click(screen.getByRole("button", { name: "common.clear" }));
    expect(importExportMock.clearSelection).toHaveBeenCalled();
  });

  it("should reset tab content scroll position when switching settings tabs", () => {
    const { container } = renderSettingsPage();
    const scrollContainer = container.querySelector(
      ".overflow-y-auto",
    ) as HTMLDivElement | null;

    expect(scrollContainer).not.toBeNull();

    scrollContainer!.scrollTop = 640;
    fireEvent.click(screen.getByText("settings.tabAdvanced"));

    expect(scrollContainer!.scrollTop).toBe(0);
  });

  it("should pass onImportSuccess callback to useImportExport hook", async () => {
    const onImportSuccess = vi.fn();

    renderSettingsPage({ onImportSuccess });

    expect(useImportExportSpy).toHaveBeenCalledWith(
      expect.objectContaining({ onImportSuccess }),
    );
    expect(lastUseImportExportOptions?.onImportSuccess).toBe(onImportSuccess);

    if (typeof lastUseImportExportOptions?.onImportSuccess === "function") {
      await lastUseImportExportOptions.onImportSuccess();
    }
    expect(onImportSuccess).toHaveBeenCalledTimes(1);
  });

  /** Opens every collapsed accordion section of the current tab. */
  async function expandAllSections() {
    for (let i = 0; i < 20; i++) {
      const closed = Array.from(
        document.querySelectorAll<HTMLButtonElement>(
          'h3[data-state="closed"] > button[aria-expanded="false"]',
        ),
      );
      if (closed.length === 0) return;
      await act(async () => {
        closed.forEach((trigger) => fireEvent.click(trigger));
      });
    }
    throw new Error("accordion sections kept collapsing");
  }

  it("no Save button anywhere in Settings, with every section expanded (UX-08)", async () => {
    Element.prototype.scrollIntoView ??= vi.fn();
    // every backend call fails fast: the panels render their (error) state
    // (pricing loads, so its defaults table is really rendered)
    server.use(
      http.post("http://tauri.local/get_model_pricing", () =>
        HttpResponse.json([]),
      ),
      http.post("http://tauri.local/get_default_cost_multiplier", () =>
        HttpResponse.json("1"),
      ),
      http.post("http://tauri.local/get_pricing_model_source", () =>
        HttpResponse.json("response"),
      ),
      http.post("http://tauri.local/:command", () =>
        HttpResponse.text("unavailable in this test", { status: 500 }),
      ),
    );
    renderSettingsPage();
    const noSaveButton = () =>
      expect(screen.queryAllByRole("button", { name: /common\.save/ })).toEqual(
        [],
      );

    noSaveButton();

    fireEvent.click(screen.getByText("settings.tabAdvanced"));
    await expandAllSections();
    // the auto-saving panels are really rendered (not vacuous)
    expect(await screen.findByLabelText("streamCheck.timeout")).toBeVisible();
    expect(
      screen.getByText("settings.advanced.logConfig.title"),
    ).toBeInTheDocument();
    noSaveButton();

    fireEvent.click(screen.getByText("settings.tabProxy"));
    await expandAllSections();
    expect(
      await screen.findByLabelText("proxy.settings.fields.listenPort.label"),
    ).toBeVisible();
    expect(
      await screen.findByLabelText("settings.globalProxy.label"),
    ).toBeVisible();
    expect(
      await screen.findByLabelText("proxy.autoFailover.maxRetries"),
    ).toBeVisible();
    noSaveButton();

    fireEvent.click(screen.getByText("usage.title"));
    // the usage dashboard is lazy-loaded
    await screen.findByText("settings.advanced.pricing.title");
    await expandAllSections();
    expect(
      await screen.findAllByLabelText("a11y.costMultiplierFor"),
    ).not.toHaveLength(0);
    noSaveButton();

    fireEvent.click(screen.getByText("settings.tabAuth"));
    noSaveButton();
  });

  it("directory edits auto-save, debounced (UX-08)", async () => {
    vi.useFakeTimers();
    try {
      const onOpenChange = vi.fn();
      renderSettingsPage({ onOpenChange });

      fireEvent.click(screen.getByText("settings.tabAdvanced"));
      fireEvent.click(screen.getByText("settings.advanced.configDir.title"));
      fireEvent.click(screen.getByText("change-directory"));
      fireEvent.click(screen.getByText("change-app-config"));
      // Debounced: nothing saved while the user is still typing.
      expect(settingsMock.saveSettings).not.toHaveBeenCalled();

      await act(async () => {
        vi.advanceTimersByTime(1000);
      });
      expect(settingsMock.saveSettings).toHaveBeenCalledTimes(1);
      expect(settingsMock.saveSettings).toHaveBeenCalledWith(undefined, {
        silent: true,
      });
      expect(onOpenChange).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("a pending directory save is flushed on tab switch (UX-08)", async () => {
    renderSettingsPage();
    fireEvent.click(screen.getByText("settings.tabAdvanced"));
    fireEvent.click(screen.getByText("settings.advanced.configDir.title"));
    fireEvent.click(screen.getByText("change-directory"));
    expect(settingsMock.saveSettings).not.toHaveBeenCalled();

    fireEvent.click(screen.getByText("settings.tabGeneral"));
    await waitFor(() =>
      expect(settingsMock.saveSettings).toHaveBeenCalledTimes(1),
    );
  });

  it("search finds a setting on another tab and opens it (UX-08)", async () => {
    renderSettingsPage();
    expect(screen.getByTestId("tab-general")).toBeInTheDocument();

    const search = screen.getByRole("combobox", {
      name: "settings.search.label",
    });
    // t() returns keys in tests, so search by a word from the key.
    fireEvent.change(search, { target: { value: "logConfig" } });
    const option = screen.getByRole("option", {
      name: /settings\.advanced\.logConfig\.title/,
    });
    expect(option).toHaveTextContent("settings.tabAdvanced");

    fireEvent.keyDown(search, { key: "Enter" });
    expect(await screen.findByTestId("tab-advanced")).toBeInTheDocument();
    await waitFor(() =>
      expect(
        document.querySelector('[data-settings-section="logConfig"]'),
      ).toHaveAttribute("data-state", "open"),
    );

    fireEvent.change(search, { target: { value: "authCenter" } });
    fireEvent.click(
      screen.getByRole("option", { name: /settings\.authCenter\.title/ }),
    );
    expect(await screen.findByTestId("tab-auth")).toBeInTheDocument();

    fireEvent.change(search, { target: { value: "no-such-setting" } });
    expect(screen.getByText("settings.search.noResults")).toBeInTheDocument();
  });

  it("should show restart prompt and allow immediate restart after save", async () => {
    settingsMock = createSettingsMock({
      requiresRestart: true,
      saveSettings: vi.fn().mockResolvedValue({ requiresRestart: true }),
    });

    renderSettingsPage();

    expect(
      await screen.findByText("settings.restartRequired"),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByText("settings.restartNow"));

    await waitFor(() => {
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.devModeRestartHint",
        expect.objectContaining({ closeButton: true }),
      );
    });
  });

  it("should allow postponing restart without restarting or closing", async () => {
    const onOpenChange = vi.fn();
    settingsMock = createSettingsMock({ requiresRestart: true });

    renderSettingsPage({ onOpenChange });

    expect(
      await screen.findByText("settings.restartRequired"),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByText("settings.restartLater"));

    await waitFor(() => {
      expect(settingsMock.acknowledgeRestart).toHaveBeenCalledTimes(1);
    });
    expect(onOpenChange).not.toHaveBeenCalled();

    expect(settingsApi.restart).not.toHaveBeenCalled();
    expect(toastSuccessMock).not.toHaveBeenCalled();
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("should trigger directory management callbacks inside advanced tab", () => {
    renderSettingsPage();

    fireEvent.click(screen.getByText("settings.tabAdvanced"));
    fireEvent.click(screen.getByText("settings.advanced.configDir.title"));

    fireEvent.click(screen.getByText("browse-directory"));
    expect(settingsMock.browseDirectory).toHaveBeenCalledWith("claude");

    fireEvent.click(screen.getByText("reset-directory"));
    expect(settingsMock.resetDirectory).toHaveBeenCalledWith("claude");

    fireEvent.click(screen.getByText("change-directory"));
    expect(settingsMock.updateDirectory).toHaveBeenCalledWith(
      "codex",
      "/new/path",
    );

    fireEvent.click(screen.getByText("browse-app-config"));
    expect(settingsMock.browseAppConfigDir).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByText("reset-app-config"));
    expect(settingsMock.resetAppConfigDir).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByText("change-app-config"));
    expect(settingsMock.updateAppConfigDir).toHaveBeenCalledWith("/app/new");
  });
});
