import { createRef, useRef } from "react";
import {
  render,
  screen,
  waitFor,
  act,
  fireEvent,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi, beforeEach } from "vitest";
import { toast } from "sonner";

import UnifiedSkillsPanel, {
  type UnifiedSkillsPanelHandle,
} from "@/components/skills/UnifiedSkillsPanel";
import type { InstalledSkill } from "@/hooks/useSkills";
import { VIEW_STORAGE_KEY, useAppNavigation } from "@/hooks/useAppNavigation";
import type { VisibleApps } from "@/types";

const scanUnmanagedMock = vi.fn();
const toggleSkillAppMock = vi.fn();
const uninstallSkillMock = vi.fn();
const importSkillsMock = vi.fn();
const installFromZipMock = vi.fn();
const deleteSkillBackupMock = vi.fn();
const restoreSkillBackupMock = vi.fn();
const checkUpdatesMock = vi.fn();
let mockInstalledSkills: InstalledSkill[] = [];

const SHARED_SKILL = {
  directory: "shared-skill",
  name: "Shared Skill",
  description: "Imported from Grok Build",
  foundIn: ["grokbuild"],
  path: "/tmp/shared-skill",
};
// What useScanUnmanagedSkills currently holds; tests swap it to simulate a
// new scan result.
let unmanagedSkillsData = [SHARED_SKILL];

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

vi.mock("@/hooks/useSkills", () => ({
  useInstalledSkills: () => ({
    data: mockInstalledSkills,
    isLoading: false,
  }),
  useSkillBackups: () => ({
    data: [],
    refetch: vi.fn(),
    isFetching: false,
  }),
  useDeleteSkillBackup: () => ({
    mutateAsync: deleteSkillBackupMock,
    isPending: false,
  }),
  useToggleSkillApp: () => ({
    mutateAsync: toggleSkillAppMock,
  }),
  useRestoreSkillBackup: () => ({
    mutateAsync: restoreSkillBackupMock,
    isPending: false,
  }),
  useUninstallSkill: () => ({
    mutateAsync: uninstallSkillMock,
  }),
  useScanUnmanagedSkills: () => ({
    data: unmanagedSkillsData,
    refetch: scanUnmanagedMock,
  }),
  useImportSkillsFromApps: () => ({
    mutateAsync: importSkillsMock,
  }),
  useInstallSkillsFromZip: () => ({
    mutateAsync: installFromZipMock,
  }),
  useCheckSkillUpdates: () => ({
    data: undefined,
    refetch: checkUpdatesMock,
    isFetching: false,
  }),
  useUpdateSkill: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
}));

describe("UnifiedSkillsPanel", () => {
  beforeEach(() => {
    unmanagedSkillsData = [SHARED_SKILL];
    scanUnmanagedMock.mockResolvedValue({
      data: [
        {
          directory: "shared-skill",
          name: "Shared Skill",
          description: "Imported from Grok Build",
          foundIn: ["grokbuild"],
          path: "/tmp/shared-skill",
        },
      ],
    });
    toggleSkillAppMock.mockReset();
    uninstallSkillMock.mockReset();
    importSkillsMock.mockReset();
    installFromZipMock.mockReset();
    deleteSkillBackupMock.mockReset();
    restoreSkillBackupMock.mockReset();
    checkUpdatesMock.mockReset();
    mockInstalledSkills = [];
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
    vi.mocked(toast.info).mockReset();
    vi.mocked(toast.warning).mockReset();
  });

  const runCheckUpdates = async () => {
    const ref = createRef<UnifiedSkillsPanelHandle>();
    render(
      <UnifiedSkillsPanel
        ref={ref}
        onOpenDiscovery={() => {}}
        currentApp="claude"
      />,
    );
    await act(async () => {
      await ref.current?.checkUpdates();
    });
  };

  it("shows an error toast (not 'no updates') when the update check fails", async () => {
    checkUpdatesMock.mockResolvedValue({
      isError: true,
      error: new Error("ipc exploded"),
      data: undefined,
    });

    await runCheckUpdates();

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        "skills.checkUpdatesFailed",
        expect.objectContaining({ description: "ipc exploded" }),
      );
    });
    expect(checkUpdatesMock).toHaveBeenCalledWith({ throwOnError: true });
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("shows an error toast when refetch rejects", async () => {
    checkUpdatesMock.mockRejectedValue(new Error("rejected"));

    await runCheckUpdates();

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        "skills.checkUpdatesFailed",
        expect.objectContaining({ description: "rejected" }),
      );
    });
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("reports how many skills could not be checked", async () => {
    checkUpdatesMock.mockResolvedValue({
      isError: false,
      data: {
        updates: [],
        failed: [
          {
            skillId: "owner/repo:a",
            name: "a",
            repo: "owner/repo",
            error: "timeout",
          },
          {
            skillId: "owner/repo:b",
            name: "b",
            repo: "owner/repo",
            error: "timeout",
          },
        ],
      },
    });

    await runCheckUpdates();

    await waitFor(() => {
      expect(toast.warning).toHaveBeenCalledWith(
        "skills.updatesCheckPartial",
        expect.anything(),
      );
    });
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("still shows 'no updates' when every repo was checked", async () => {
    checkUpdatesMock.mockResolvedValue({
      isError: false,
      data: { updates: [], failed: [] },
    });

    await runCheckUpdates();

    await waitFor(() => {
      expect(toast.success).toHaveBeenCalledWith(
        "skills.noUpdates",
        expect.anything(),
      );
    });
    expect(toast.warning).not.toHaveBeenCalled();
    expect(toast.error).not.toHaveBeenCalled();
  });

  it("opens the import dialog without crashing when app toggles render", async () => {
    const ref = createRef<UnifiedSkillsPanelHandle>();

    render(
      <UnifiedSkillsPanel
        ref={ref}
        onOpenDiscovery={() => {}}
        currentApp="claude"
      />,
    );

    await act(async () => {
      await ref.current?.openImport();
    });

    await waitFor(() => {
      expect(screen.getByText("skills.import")).toBeInTheDocument();
      expect(screen.getByText("Shared Skill")).toBeInTheDocument();
      expect(screen.getByText("/tmp/shared-skill")).toBeInTheDocument();
    });

    await act(async () => {
      screen.getByText("skills.importSelected").click();
    });

    await waitFor(() => {
      expect(importSkillsMock).toHaveBeenCalledWith([
        {
          directory: "shared-skill",
          apps: expect.objectContaining({ grokbuild: true }),
        },
      ]);
    });
  });

  it("disables a skill's app toggles until its pending toggle finishes", async () => {
    mockInstalledSkills = [
      {
        id: "owner/repo:demo",
        name: "Demo",
        directory: "demo",
        repoOwner: "owner",
        repoName: "repo",
        apps: {
          claude: true,
          codex: false,
          gemini: false,
          grokbuild: false,
          opencode: false,
          openclaw: false,
          hermes: false,
        },
        installedAt: 1,
        updatedAt: 0,
      },
    ];
    let finishToggle: () => void = () => {};
    toggleSkillAppMock.mockImplementation(
      () =>
        new Promise<boolean>((resolve) => {
          finishToggle = () => resolve(true);
        }),
    );

    render(
      <UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />,
    );
    const codex = screen.getByRole("button", { name: "Codex" });
    const claude = screen.getByRole("button", { name: "Claude" });
    expect(codex).toBeEnabled();

    fireEvent.click(codex);
    await waitFor(() => expect(codex).toBeDisabled());
    expect(claude).toBeDisabled();
    fireEvent.click(claude);
    expect(toggleSkillAppMock).toHaveBeenCalledTimes(1);
    expect(toggleSkillAppMock).toHaveBeenCalledWith({
      id: "owner/repo:demo",
      app: "codex",
      enabled: true,
    });

    await act(async () => {
      finishToggle();
    });
    await waitFor(() => expect(codex).toBeEnabled());
    expect(claude).toBeEnabled();
  });

  describe("import dialog (CCS-273)", () => {
    const ALL_VISIBLE: VisibleApps = {
      claude: true,
      "claude-desktop": true,
      codex: true,
      gemini: true,
      grokbuild: true,
      opencode: true,
      openclaw: true,
      hermes: true,
    };

    /** App shell stand-in: Escape navigation plus a toolbar-style trigger. */
    function SkillsShell() {
      const { currentView } = useAppNavigation(ALL_VISIBLE);
      const panelRef = useRef<UnifiedSkillsPanelHandle>(null);
      return (
        <>
          <span data-testid="view">{currentView}</span>
          {currentView === "skills" && (
            <>
              <button
                type="button"
                onClick={() => panelRef.current?.openImport()}
              >
                open import
              </button>
              <UnifiedSkillsPanel
                ref={panelRef}
                onOpenDiscovery={() => {}}
                currentApp="claude"
              />
            </>
          )}
        </>
      );
    }

    const openImportDialog = async () => {
      const user = userEvent.setup();
      const utils = render(<SkillsShell />);
      const trigger = screen.getByRole("button", { name: "open import" });
      await user.click(trigger);
      const dialog = await screen.findByRole("dialog", {
        name: "skills.import",
      });
      return { ...utils, user, trigger, dialog };
    };

    beforeEach(() => {
      localStorage.setItem(VIEW_STORAGE_KEY, "skills");
    });

    afterEach(() => {
      localStorage.clear();
    });

    it("is a described modal dialog that keeps focus inside and returns it to the trigger", async () => {
      const { user, trigger, dialog } = await openImportDialog();

      expect(dialog).toHaveAccessibleDescription("skills.importDescription");
      await waitFor(() =>
        expect(dialog).toContainElement(document.activeElement as HTMLElement),
      );
      for (let i = 0; i < 12; i += 1) {
        await user.tab();
        expect(dialog).toContainElement(document.activeElement as HTMLElement);
      }

      await user.click(
        within(dialog).getByRole("button", { name: "common.cancel" }),
      );
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      await waitFor(() => expect(trigger).toHaveFocus());
    });

    it("closes on Escape and stays on the Skills view", async () => {
      const { user, trigger } = await openImportDialog();

      await user.keyboard("{Escape}");

      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
      expect(screen.getByTestId("view")).toHaveTextContent("skills");
      await waitFor(() => expect(trigger).toHaveFocus());
    });

    it("labels each checkbox with its skill name", async () => {
      const { dialog } = await openImportDialog();

      expect(
        within(dialog).getByRole("checkbox", { name: "Shared Skill" }),
      ).toBeChecked();
    });

    it("starts a fresh selection when a new scan result arrives", async () => {
      const { user, dialog, rerender } = await openImportDialog();

      await user.click(
        within(dialog).getByRole("checkbox", { name: "Shared Skill" }),
      );
      expect(
        within(dialog).getByRole("button", { name: "skills.importSelected" }),
      ).toBeDisabled();

      // A background refetch finds one more skill while the dialog is open.
      unmanagedSkillsData = [
        SHARED_SKILL,
        {
          directory: "new-skill",
          name: "New Skill",
          description: "Found in Codex",
          foundIn: ["codex"],
          path: "/tmp/new-skill",
        },
      ];
      rerender(<SkillsShell />);

      const refreshed = screen.getByRole("dialog", { name: "skills.import" });
      expect(
        within(refreshed).getByRole("checkbox", { name: "Shared Skill" }),
      ).toBeChecked();
      expect(
        within(refreshed).getByRole("checkbox", { name: "New Skill" }),
      ).toBeChecked();

      await user.click(
        within(refreshed).getByRole("button", {
          name: "skills.importSelected",
        }),
      );
      await waitFor(() => {
        expect(importSkillsMock).toHaveBeenCalledWith([
          {
            directory: "shared-skill",
            apps: expect.objectContaining({ grokbuild: true }),
          },
          {
            directory: "new-skill",
            apps: expect.objectContaining({ codex: true, grokbuild: false }),
          },
        ]);
      });
    });
  });
});
