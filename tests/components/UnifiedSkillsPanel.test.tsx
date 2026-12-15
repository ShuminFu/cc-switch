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
import type { InstalledSkill } from "@/hooks/useSkills";

const scanUnmanagedMock = vi.fn();
const toggleSkillAppMock = vi.fn();
const uninstallSkillMock = vi.fn();
const importSkillsMock = vi.fn();
const installFromZipMock = vi.fn();
const deleteSkillBackupMock = vi.fn();
const restoreSkillBackupMock = vi.fn();
const checkUpdatesMock = vi.fn();
let mockInstalledSkills: InstalledSkill[] = [];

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
});
