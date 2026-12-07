import { createRef } from "react";
import {
  render,
  screen,
  waitFor,
  act,
  fireEvent,
} from "@testing-library/react";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { toast } from "sonner";

import UnifiedSkillsPanel, {
  type UnifiedSkillsPanelHandle,
} from "@/components/skills/UnifiedSkillsPanel";
import { skillsApi } from "@/lib/api";
import type { InstalledSkill } from "@/lib/api/skills";

const localSkill = (directory: string): InstalledSkill => ({
  id: `local:${directory}`,
  name: directory,
  directory,
  apps: {
    claude: true,
    codex: false,
    gemini: false,
    opencode: false,
    openclaw: false,
    hermes: false,
  },
  installedAt: 0,
  updatedAt: 0,
});

let installedSkillsData: InstalledSkill[] = [];
const scanUnmanagedMock = vi.fn();
const toggleSkillAppMock = vi.fn();
const uninstallSkillMock = vi.fn();
const importSkillsMock = vi.fn();
const installFromZipMock = vi.fn();
const deleteSkillBackupMock = vi.fn();
const restoreSkillBackupMock = vi.fn();
const checkUpdatesMock = vi.fn();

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
    data: [],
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
    installedSkillsData = [];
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
  });

  const renderPanel = () => {
    const ref = createRef<UnifiedSkillsPanelHandle>();
    render(
      <UnifiedSkillsPanel
        ref={ref}
        onOpenDiscovery={() => {}}
        currentApp="claude"
      />,
    );
    return ref;
  };

  it("shows a translated toast instead of raw JSON when ZIP install fails", async () => {
    vi.spyOn(skillsApi, "openZipFileDialog").mockResolvedValue(
      "/tmp/skills.zip",
    );
    installFromZipMock.mockRejectedValue(
      JSON.stringify({
        code: "NO_SKILLS_IN_ZIP",
        context: {},
        suggestion: "checkZipContent",
      }),
    );
    const ref = renderPanel();

    await act(async () => {
      await ref.current?.openInstallFromZip();
    });

    expect(toast.error).toHaveBeenCalledWith("skills.installFailed", {
      description:
        "skills.error.noSkillsInZip\n\nskills.error.suggestion.checkZipContent",
    });
  });

  it("reports check-update failures instead of claiming there are no updates", async () => {
    checkUpdatesMock.mockRejectedValue(
      JSON.stringify({
        code: "DOWNLOAD_TIMEOUT",
        context: { owner: "acme", name: "skills", timeout: "60" },
        suggestion: "checkNetwork",
      }),
    );
    const ref = renderPanel();

    await act(async () => {
      await ref.current?.checkUpdates();
    });

    expect(checkUpdatesMock).toHaveBeenCalledWith({ throwOnError: true });
    expect(toast.error).toHaveBeenCalledWith("common.error", {
      description:
        "skills.error.downloadTimeout\n\nskills.error.suggestion.checkNetwork",
    });
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("exports all installed skills as a ZIP and reports the saved path", async () => {
    installedSkillsData = [localSkill("alpha"), localSkill("beta")];
    const exportZip = vi
      .spyOn(skillsApi, "exportZip")
      .mockResolvedValue("/tmp/x.zip");
    renderPanel();

    await act(async () => {
      fireEvent.click(
        screen.getByRole("button", { name: "skills.export.all" }),
      );
    });

    await waitFor(() => {
      expect(exportZip).toHaveBeenCalledWith(["alpha", "beta"]);
      expect(toast.success).toHaveBeenCalledWith("skills.export.success", {
        closeButton: true,
      });
    });
  });

  it("exports a single skill from its row", async () => {
    installedSkillsData = [localSkill("alpha"), localSkill("beta")];
    const exportZip = vi
      .spyOn(skillsApi, "exportZip")
      .mockResolvedValue("/tmp/beta.zip");
    renderPanel();

    const rowButtons = screen.getAllByRole("button", {
      name: "skills.export.button",
    });
    expect(rowButtons).toHaveLength(2);
    await act(async () => {
      fireEvent.click(rowButtons[1]);
    });

    await waitFor(() => {
      expect(exportZip).toHaveBeenCalledWith(["beta"]);
    });
  });

  it("shows no toast when the export dialog is cancelled", async () => {
    installedSkillsData = [localSkill("alpha"), localSkill("beta")];
    const exportZip = vi.spyOn(skillsApi, "exportZip").mockResolvedValue(null);
    renderPanel();

    await act(async () => {
      fireEvent.click(
        screen.getByRole("button", { name: "skills.export.all" }),
      );
    });

    await waitFor(() => {
      expect(exportZip).toHaveBeenCalledTimes(1);
    });
    expect(toast.success).not.toHaveBeenCalled();
    expect(toast.error).not.toHaveBeenCalled();
  });

  it("reports a failed export with the translated skill error", async () => {
    installedSkillsData = [localSkill("alpha")];
    vi.spyOn(skillsApi, "exportZip").mockRejectedValue(
      JSON.stringify({
        code: "SKILL_NOT_FOUND",
        context: { directory: "alpha" },
      }),
    );
    renderPanel();

    await act(async () => {
      fireEvent.click(
        screen.getByRole("button", { name: "skills.export.all" }),
      );
    });

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith("skills.export.failed", {
        description: "skills.error.skillNotFound",
      });
    });
  });

  it("disables export all when no skills are installed", () => {
    renderPanel();

    expect(
      screen.getByRole("button", { name: "skills.export.all" }),
    ).toBeDisabled();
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
});
