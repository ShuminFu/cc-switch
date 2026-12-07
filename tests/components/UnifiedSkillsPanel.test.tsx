import { createRef } from "react";
import { render, screen, waitFor, act, within } from "@testing-library/react";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { toast } from "sonner";

import UnifiedSkillsPanel, {
  type UnifiedSkillsPanelHandle,
} from "@/components/skills/UnifiedSkillsPanel";
import { skillsApi } from "@/lib/api";
import type { InstalledSkill, SkillUpdateInfo } from "@/hooks/useSkills";

const scanUnmanagedMock = vi.fn();
const toggleSkillAppMock = vi.fn();
const uninstallSkillMock = vi.fn();
const importSkillsMock = vi.fn();
const installFromZipMock = vi.fn();
const deleteSkillBackupMock = vi.fn();
const restoreSkillBackupMock = vi.fn();
const updateSkillMock = vi.fn();
let installedSkillsData: InstalledSkill[] = [];
let skillUpdatesData: SkillUpdateInfo[] = [];

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
  },
}));

vi.mock("@/hooks/useSkills", () => ({
  useInstalledSkills: () => ({
    data: installedSkillsData,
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
    data: [
      {
        directory: "shared-skill",
        name: "Shared Skill",
        description: "Imported from Grok Build",
        foundIn: ["grokbuild"],
        path: "/tmp/shared-skill",
      },
    ],
    refetch: scanUnmanagedMock,
  }),
  useImportSkillsFromApps: () => ({
    mutateAsync: importSkillsMock,
  }),
  useInstallSkillsFromZip: () => ({
    mutateAsync: installFromZipMock,
  }),
  useCheckSkillUpdates: () => ({
    data: skillUpdatesData,
    refetch: vi.fn(),
    isFetching: false,
  }),
  useUpdateSkill: () => ({
    mutateAsync: updateSkillMock,
    isPending: false,
  }),
}));

describe("UnifiedSkillsPanel", () => {
  beforeEach(() => {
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
    updateSkillMock.mockReset();
    installedSkillsData = [];
    skillUpdatesData = [];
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

  describe("structured skill errors", () => {
    const zipTooLarge = JSON.stringify({
      code: "ARCHIVE_TOO_LARGE",
      context: { limit: "512 MB", maxEntries: "10000" },
      suggestion: "checkZipContent",
    });
    const repoTooLarge = JSON.stringify({
      code: "ARCHIVE_TOO_LARGE",
      context: { limit: "512 MB", maxEntries: "10000" },
      suggestion: "checkRepoUrl",
    });

    const makeSkill = (id: string, name: string): InstalledSkill => ({
      id,
      name,
      directory: id,
      repoOwner: "owner",
      repoName: "repo",
      apps: {
        claude: true,
        "claude-desktop": false,
        codex: false,
        gemini: false,
        grokbuild: false,
        opencode: false,
        openclaw: false,
        hermes: false,
      },
      installedAt: 0,
      updatedAt: 0,
    });

    const lastToastError = () => {
      const calls = vi.mocked(toast.error).mock.calls;
      expect(calls.length).toBeGreaterThan(0);
      const [title, opts] = calls[calls.length - 1];
      return { title, description: String(opts?.description ?? "") };
    };

    it("localizes ARCHIVE_TOO_LARGE from a local ZIP install", async () => {
      vi.spyOn(skillsApi, "openZipFileDialog").mockResolvedValue(
        "/tmp/big.zip",
      );
      installFromZipMock.mockRejectedValue(zipTooLarge);
      const ref = createRef<UnifiedSkillsPanelHandle>();
      render(
        <UnifiedSkillsPanel
          ref={ref}
          onOpenDiscovery={() => {}}
          currentApp="claude"
        />,
      );

      await act(async () => {
        await ref.current?.openInstallFromZip();
      });

      const { title, description } = lastToastError();
      expect(title).toBe("skills.installFailed");
      expect(description).not.toContain('"code":"ARCHIVE_TOO_LARGE"');
      expect(description).toContain("skills.error.archiveTooLarge");
      expect(description).toContain("skills.error.suggestion.checkZipContent");
    });

    it("keeps the raw text for non-structured ZIP install errors", async () => {
      vi.spyOn(skillsApi, "openZipFileDialog").mockResolvedValue(
        "/tmp/bad.zip",
      );
      installFromZipMock.mockRejectedValue("disk full");
      const ref = createRef<UnifiedSkillsPanelHandle>();
      render(
        <UnifiedSkillsPanel
          ref={ref}
          onOpenDiscovery={() => {}}
          currentApp="claude"
        />,
      );

      await act(async () => {
        await ref.current?.openInstallFromZip();
      });

      const { title, description } = lastToastError();
      expect(title).toBe("skills.installFailed");
      expect(description).toBe("disk full");
    });

    it("localizes ARCHIVE_TOO_LARGE from a single skill update", async () => {
      installedSkillsData = [makeSkill("skill-a", "Skill A")];
      skillUpdatesData = [{ id: "skill-a", name: "Skill A", remoteHash: "h" }];
      updateSkillMock.mockRejectedValue(repoTooLarge);
      render(
        <UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />,
      );

      await act(async () => {
        screen.getByTitle("skills.update").click();
      });

      await waitFor(() => expect(toast.error).toHaveBeenCalled());
      const { title, description } = lastToastError();
      expect(title).toBe("skills.updateFailed");
      expect(description).not.toContain('"code":"ARCHIVE_TOO_LARGE"');
      expect(description).toContain("skills.error.archiveTooLarge");
      expect(description).toContain("skills.error.suggestion.checkRepoUrl");
    });

    it("localizes per-skill errors in update-all and keeps going", async () => {
      installedSkillsData = [
        makeSkill("skill-a", "Skill A"),
        makeSkill("skill-b", "Skill B"),
      ];
      skillUpdatesData = [
        { id: "skill-a", name: "Skill A", remoteHash: "h1" },
        { id: "skill-b", name: "Skill B", remoteHash: "h2" },
      ];
      updateSkillMock
        .mockRejectedValueOnce(repoTooLarge)
        .mockResolvedValueOnce(makeSkill("skill-b", "Skill B"));
      render(
        <UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />,
      );

      await act(async () => {
        screen.getByText("skills.updateAll").click();
      });

      await waitFor(() =>
        expect(toast.success).toHaveBeenCalledWith(
          "skills.updateAllSuccess",
          expect.anything(),
        ),
      );
      expect(updateSkillMock).toHaveBeenCalledTimes(2);
      expect(toast.error).toHaveBeenCalledTimes(1);
      const { title, description } = lastToastError();
      expect(title).toBe("skills.updateFailed");
      expect(description.startsWith("Skill A: ")).toBe(true);
      expect(description).not.toContain('"code":"ARCHIVE_TOO_LARGE"');
      expect(description).toContain("skills.error.archiveTooLarge");
      expect(description).toContain("skills.error.suggestion.checkRepoUrl");
    });

    it("localizes APP_ENTRY_BACKUP_FAILED when toggling an app", async () => {
      installedSkillsData = [makeSkill("skill-a", "Skill A")];
      toggleSkillAppMock.mockRejectedValue(
        JSON.stringify({
          code: "APP_ENTRY_BACKUP_FAILED",
          context: {
            path: "/home/u/.codex/skills/skill-a",
            error: "disk full",
          },
          suggestion: "checkPermission",
        }),
      );
      render(
        <UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />,
      );

      // 行内按钮依次为各应用开关（SKILLS_APP_IDS 顺序：claude、codex…）与卸载按钮
      const row = screen.getByText("Skill A").closest(".group") as HTMLElement;
      const codexToggle = within(row).getAllByRole("button")[1];
      await act(async () => {
        codexToggle.click();
      });

      await waitFor(() =>
        expect(toggleSkillAppMock).toHaveBeenCalledWith({
          id: "skill-a",
          app: "codex",
          enabled: true,
        }),
      );
      await waitFor(() => expect(toast.error).toHaveBeenCalled());
      const { title, description } = lastToastError();
      expect(title).toBe("common.error");
      expect(description).not.toContain('"code":"APP_ENTRY_BACKUP_FAILED"');
      expect(description).toContain("skills.error.appEntryBackupFailed");
      expect(description).toContain("skills.error.suggestion.checkPermission");
    });
  });
});
