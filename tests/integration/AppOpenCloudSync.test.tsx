import { Suspense, type ComponentType } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { describe, it, expect, beforeAll, beforeEach, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";
import { resetProviderState } from "../msw/state";
import { emitTauriEvent } from "../msw/tauriMocks";

// Real App + real SettingsPage with the real Radix tabs; only the heavy
// sections inside Settings are stubbed.

const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: (...args: unknown[]) => toastErrorMock(...args),
    warning: vi.fn(),
    info: vi.fn(),
  },
}));

vi.mock("@/components/providers/ProviderList", () => ({
  ProviderList: () => <div data-testid="provider-list" />,
}));

vi.mock("@/components/UpdateBadge", () => ({
  UpdateBadge: () => null,
}));

const { settingsMock, importExportMock } = vi.hoisted(() => ({
  settingsMock: {
    settings: {
      showInTray: true,
      minimizeToTrayOnClose: true,
      enableClaudePluginIntegration: false,
      language: "zh",
    },
    isLoading: false,
    isSaving: false,
    isPortable: false,
    appConfigDir: "/app-config",
    resolvedDirs: { claude: "/claude", codex: "/codex" },
    requiresRestart: false,
    updateSettings: () => {},
    updateDirectory: () => {},
    updateAppConfigDir: () => {},
    browseDirectory: () => {},
    browseAppConfigDir: () => {},
    resetDirectory: () => {},
    resetAppConfigDir: () => {},
    saveSettings: async () => ({ requiresRestart: false }),
    autoSaveSettings: async () => ({ requiresRestart: false }),
    resetSettings: () => {},
    acknowledgeRestart: () => {},
  },
  importExportMock: {
    selectedFile: "",
    status: "idle",
    errorMessage: null,
    backupId: null,
    isImporting: false,
    selectImportFile: () => {},
    importConfig: () => {},
    exportConfig: () => {},
    clearSelection: () => {},
    // Stable identity, like the real useCallback.
    resetStatus: () => {},
  },
}));

vi.mock("@/hooks/useSettings", () => ({
  useSettings: () => settingsMock,
}));

vi.mock("@/hooks/useImportExport", () => ({
  useImportExport: () => importExportMock,
}));

const { stub } = vi.hoisted(() => ({
  stub: (label: string) => () => <div>{label}</div>,
}));

vi.mock("@/components/settings/LanguageSettings", () => ({
  LanguageSettings: stub("language-settings"),
}));
vi.mock("@/components/settings/ThemeSettings", () => ({
  ThemeSettings: stub("theme-settings"),
}));
vi.mock("@/components/settings/WindowSettings", () => ({
  WindowSettings: stub("window-settings"),
}));
vi.mock("@/components/settings/AppVisibilitySettings", () => ({
  AppVisibilitySettings: stub("app-visibility-settings"),
}));
vi.mock("@/components/settings/SkillStorageLocationSettings", () => ({
  SkillStorageLocationSettings: stub("skill-storage-settings"),
}));
vi.mock("@/components/settings/SkillSyncMethodSettings", () => ({
  SkillSyncMethodSettings: stub("skill-sync-settings"),
}));
vi.mock("@/components/settings/TerminalSettings", () => ({
  TerminalSettings: stub("terminal-settings"),
}));
vi.mock("@/components/settings/CodexAuthSettings", () => ({
  CodexAuthSettings: stub("codex-auth-settings"),
}));
vi.mock("@/components/settings/DirectorySettings", () => ({
  DirectorySettings: stub("directory-settings"),
}));
vi.mock("@/components/settings/ImportExportSection", () => ({
  ImportExportSection: stub("import-export-section"),
}));
vi.mock("@/components/settings/BackupListSection", () => ({
  BackupListSection: stub("backup-list-section"),
}));
vi.mock("@/components/settings/WebdavSyncSection", () => ({
  WebdavSyncSection: stub("webdav-sync-section"),
}));
vi.mock("@/components/settings/AboutSection", () => ({
  AboutSection: stub("about-section"),
}));
vi.mock("@/components/settings/ProxyTabContent", () => ({
  ProxyTabContent: stub("proxy-tab-content"),
}));
vi.mock("@/components/settings/LogConfigPanel", () => ({
  LogConfigPanel: stub("log-config-panel"),
}));
vi.mock("@/components/settings/AuthCenterPanel", () => ({
  AuthCenterPanel: stub("auth-center-panel"),
}));
vi.mock("@/components/usage/ConnectivityCheckConfigPanel", () => ({
  ConnectivityCheckConfigPanel: stub("connectivity-check-panel"),
}));
vi.mock("@/components/usage/UsageDashboard", () => ({
  UsageDashboard: stub("usage-dashboard"),
}));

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

const remoteChanged = {
  source: "auto",
  status: "error",
  error: "remote changed",
  errorCode: "sync.remote_changed",
};

const lastRemoteChangedAction = async (): Promise<() => void> => {
  await waitFor(() => expect(toastErrorMock).toHaveBeenCalled());
  const options = toastErrorMock.mock.calls.at(-1)![1] as {
    action: { onClick: () => void };
  };
  return options.action.onClick;
};

// The first-run notice dialog may be open in the test environment and marks
// the rest of the page aria-hidden, hence `hidden: true` and fireEvent.
const selectedTab = () =>
  screen
    .getAllByRole("tab", { hidden: true })
    .find((tab) => tab.getAttribute("aria-selected") === "true")?.textContent;

const clickTab = (name: string) => {
  const tab = screen.getByRole("tab", { name, hidden: true });
  fireEvent.mouseDown(tab);
  fireEvent.click(tab);
};

describe("Open Cloud Sync toast action", () => {
  beforeAll(async () => {
    await import("@/App");
  }, 60_000);

  beforeEach(() => {
    resetProviderState();
    toastErrorMock.mockReset();
    localStorage.removeItem("cc-switch-last-view");
  });

  it("moves to the Advanced tab on every click, also while Settings is already open", async () => {
    const { default: App } = await import("@/App");
    renderApp(App);
    await screen.findByTestId("provider-list");

    try {
      act(() => emitTauriEvent("webdav-sync-status-updated", remoteChanged));
      const firstAction = await lastRemoteChangedAction();
      act(() => firstAction());
      await waitFor(() => expect(selectedTab()).toBe("settings.tabAdvanced"));

      // The user moves on to another tab without leaving Settings.
      clickTab("settings.tabGeneral");
      await waitFor(() => expect(selectedTab()).toBe("settings.tabGeneral"));

      // A new episode: an auto success resets the dedupe, then the remote
      // changes again.
      toastErrorMock.mockClear();
      act(() =>
        emitTauriEvent("webdav-sync-status-updated", {
          source: "auto",
          status: "success",
        }),
      );
      act(() => emitTauriEvent("webdav-sync-status-updated", remoteChanged));
      const secondAction = await lastRemoteChangedAction();
      act(() => secondAction());

      await waitFor(() => expect(selectedTab()).toBe("settings.tabAdvanced"), {
        timeout: 1500,
      });
    } finally {
      // App persists the last view; later tests expect the providers view.
      localStorage.removeItem("cc-switch-last-view");
    }
  });
});
