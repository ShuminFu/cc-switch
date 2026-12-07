import { createRef } from "react";
import { render, screen, waitFor, act } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { toast } from "sonner";

import UnifiedSkillsPanel, {
  type UnifiedSkillsPanelHandle,
} from "@/components/skills/UnifiedSkillsPanel";
import { skillsApi } from "@/lib/api";
import type { InstalledSkill } from "@/lib/api/skills";

let installedSkillsState: InstalledSkill[] = [];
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
    data: installedSkillsState,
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
    installedSkillsState = [];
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

  describe("installed skills search", () => {
    const makeSkill = (
      id: string,
      name: string,
      extra: Partial<InstalledSkill> = {},
    ): InstalledSkill => ({
      id,
      name,
      directory: id,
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
      ...extra,
    });

    const SKILLS: InstalledSkill[] = [
      makeSkill("git-helper", "Commit Helper"),
      makeSkill("pdf", "PDF Tools", { description: "Read PDF files" }),
      makeSkill("review", "Reviewer", {
        repoOwner: "acme",
        repoName: "gitkit",
      }),
      makeSkill("docs", "Docs Writer", {
        description: "Summarize Git history",
      }),
      makeSkill("translate", "Translator"),
      makeSkill("plan", "Planner"),
    ];
    const ALL_NAMES = SKILLS.map((skill) => skill.name);

    const expectVisibleNames = (visible: string[]) => {
      for (const name of ALL_NAMES) {
        if (visible.includes(name)) {
          expect(screen.getByText(name)).toBeInTheDocument();
        } else {
          expect(screen.queryByText(name)).not.toBeInTheDocument();
        }
      }
    };

    const searchBox = () =>
      screen.getByRole("textbox", { name: "skills.searchPlaceholder" });

    it("filters by name, directory, description and repo", async () => {
      installedSkillsState = SKILLS;
      const user = userEvent.setup();
      renderPanel();
      expectVisibleNames(ALL_NAMES);

      await user.type(searchBox(), "git");
      expectVisibleNames(["Commit Helper", "Reviewer", "Docs Writer"]);

      await user.clear(searchBox());
      await user.type(searchBox(), "PLAN");
      expectVisibleNames(["Planner"]);
    });

    it("shows no-results text and restores the list with Escape", async () => {
      installedSkillsState = SKILLS;
      const user = userEvent.setup();
      renderPanel();

      await user.type(searchBox(), "nothing-matches");
      expect(screen.getByText("skills.noResults")).toBeInTheDocument();
      expect(screen.queryByText("skills.noInstalled")).not.toBeInTheDocument();
      expectVisibleNames([]);

      await user.keyboard("{Escape}");
      expect(searchBox()).toHaveValue("");
      expectVisibleNames(ALL_NAMES);
    });

    it("does not render the search box with five or fewer skills", () => {
      installedSkillsState = SKILLS.slice(0, 5);
      renderPanel();

      expect(
        screen.queryByRole("textbox", { name: "skills.searchPlaceholder" }),
      ).not.toBeInTheDocument();
    });
  });
});
