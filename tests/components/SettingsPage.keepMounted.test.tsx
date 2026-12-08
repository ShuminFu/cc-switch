import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { SettingsPage } from "@/components/settings/SettingsPage";

// Uses the real ui/tabs and ui/accordion (Radix) so that unmounting of closed
// accordion items and inactive tabs is exercised for real.

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

const createSettingsMock = () => ({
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
  resolvedDirs: { claude: "/claude", codex: "/codex" },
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
});

const createImportExportMock = () => ({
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
});

let settingsMock = createSettingsMock();
let importExportMock = createImportExportMock();

vi.mock("@/hooks/useSettings", () => ({
  useSettings: () => settingsMock,
}));

vi.mock("@/hooks/useImportExport", () => ({
  useImportExport: () => importExportMock,
}));

vi.mock("@/hooks/useSkills", () => ({
  useInstalledSkills: () => ({ data: [] }),
}));

vi.mock("@/lib/api", () => ({
  settingsApi: { restart: vi.fn().mockResolvedValue(true) },
}));

const webdavMounts = vi.fn();

// Stateful stand-in for the real section: its edits live in local state only,
// exactly like the real WebDAV/S3 forms before an explicit Save.
vi.mock("@/components/settings/WebdavSyncSection", async () => {
  const { useEffect, useState } = await import("react");
  return {
    WebdavSyncSection: () => {
      const [url, setUrl] = useState("");
      const [dirty, setDirty] = useState(false);
      useEffect(() => {
        webdavMounts();
      }, []);
      return (
        <div>
          <input
            aria-label="webdav url"
            value={url}
            onChange={(e) => {
              setUrl(e.target.value);
              setDirty(true);
            }}
          />
          {dirty ? <span>unsaved</span> : null}
        </div>
      );
    },
  };
});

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

const renderPage = () =>
  render(<SettingsPage open={true} onOpenChange={vi.fn()} />);

const openTab = async (
  user: ReturnType<typeof userEvent.setup>,
  name: string,
) => {
  await user.click(screen.getByRole("tab", { name }));
};

const toggleCloudSync = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(
    screen.getByRole("button", {
      name: /settings\.advanced\.cloudSync\.title/,
    }),
  );
};

describe("SettingsPage keeps the cloud sync forms mounted", () => {
  beforeEach(() => {
    settingsMock = createSettingsMock();
    importExportMock = createImportExportMock();
    webdavMounts.mockClear();
  });

  it("keeps unsaved webdav edits across accordion collapse", async () => {
    const user = userEvent.setup();
    renderPage();

    await openTab(user, "settings.tabAdvanced");
    await toggleCloudSync(user);

    const input = screen.getByLabelText("webdav url");
    await user.type(input, "https://dav.example.com");
    expect(screen.getByText("unsaved")).toBeInTheDocument();

    // Collapse: the content stays mounted but is hidden by class.
    await toggleCloudSync(user);
    const region = screen
      .getByLabelText("webdav url")
      .closest('[role="region"]');
    expect(region).toHaveAttribute("data-state", "closed");
    expect(region).toHaveClass("data-[state=closed]:hidden");

    // Re-open: value and the unsaved marker survived.
    await toggleCloudSync(user);
    expect(screen.getByLabelText("webdav url")).toHaveValue(
      "https://dav.example.com",
    );
    expect(screen.getByText("unsaved")).toBeInTheDocument();
    expect(webdavMounts).toHaveBeenCalledTimes(1);
  });

  it("keeps unsaved webdav edits across tab switches", async () => {
    const user = userEvent.setup();
    renderPage();

    await openTab(user, "settings.tabAdvanced");
    await toggleCloudSync(user);
    await user.type(
      screen.getByLabelText("webdav url"),
      "https://dav.example.com",
    );

    await openTab(user, "usage.title");
    expect(screen.getByText("usage-dashboard")).toBeInTheDocument();

    // The visited Advanced tab stays mounted while inactive, hidden by class.
    const panel = screen
      .getByLabelText("webdav url")
      .closest('[role="tabpanel"]');
    expect(panel).toHaveAttribute("data-state", "inactive");
    expect(panel).toHaveClass("data-[state=inactive]:hidden");

    await openTab(user, "settings.tabAdvanced");
    expect(panel).toHaveAttribute("data-state", "active");
    expect(screen.getByLabelText("webdav url")).toHaveValue(
      "https://dav.example.com",
    );
    expect(screen.getByText("unsaved")).toBeInTheDocument();
    // The accordion's expanded state survived as well.
    expect(
      screen.getByLabelText("webdav url").closest('[role="region"]'),
    ).toHaveAttribute("data-state", "open");
    expect(webdavMounts).toHaveBeenCalledTimes(1);
  });

  it("does not mount advanced panels before the tab is opened", async () => {
    const user = userEvent.setup();
    renderPage();

    expect(screen.getByText("language-settings")).toBeInTheDocument();
    expect(screen.queryByLabelText("webdav url")).not.toBeInTheDocument();
    expect(
      screen.queryByText("settings.advanced.cloudSync.title"),
    ).not.toBeInTheDocument();
    expect(webdavMounts).not.toHaveBeenCalled();

    await openTab(user, "usage.title");
    expect(screen.queryByLabelText("webdav url")).not.toBeInTheDocument();
    expect(webdavMounts).not.toHaveBeenCalled();

    await openTab(user, "settings.tabAdvanced");
    expect(webdavMounts).toHaveBeenCalledTimes(1);
    // Collapsed items that are not force-mounted stay unmounted.
    expect(screen.queryByText("directory-settings")).not.toBeInTheDocument();
  });
});

describe("SettingsPage tab requests", () => {
  beforeEach(() => {
    settingsMock = createSettingsMock();
    importExportMock = createImportExportMock();
    webdavMounts.mockClear();
  });

  const selectedTab = () =>
    screen
      .getAllByRole("tab")
      .find((tab) => tab.getAttribute("aria-selected") === "true")?.textContent;

  it("moves to the requested tab on every request, keeping state and import status", async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();
    const { rerender } = render(
      <SettingsPage
        open={true}
        onOpenChange={onOpenChange}
        defaultTab="advanced"
        tabRequestId={1}
      />,
    );
    expect(selectedTab()).toBe("settings.tabAdvanced");
    expect(importExportMock.resetStatus).toHaveBeenCalledTimes(1);

    await toggleCloudSync(user);
    await user.type(
      screen.getByLabelText("webdav url"),
      "https://dav.example.com",
    );
    await openTab(user, "usage.title");
    expect(selectedTab()).toBe("usage.title");

    // An unrelated re-render does not move the user's tab.
    rerender(
      <SettingsPage
        open={true}
        onOpenChange={onOpenChange}
        defaultTab="advanced"
        tabRequestId={1}
      />,
    );
    expect(selectedTab()).toBe("usage.title");

    // A new request for the same tab does.
    rerender(
      <SettingsPage
        open={true}
        onOpenChange={onOpenChange}
        defaultTab="advanced"
        tabRequestId={2}
      />,
    );
    expect(selectedTab()).toBe("settings.tabAdvanced");
    expect(screen.getByLabelText("webdav url")).toHaveValue(
      "https://dav.example.com",
    );
    expect(webdavMounts).toHaveBeenCalledTimes(1);
    // Switching tab on request does not clear a pending import status.
    expect(importExportMock.resetStatus).toHaveBeenCalledTimes(1);
  });
});
