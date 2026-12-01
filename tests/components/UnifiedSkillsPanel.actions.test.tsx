import { createRef } from "react";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import UnifiedSkillsPanel, {
  type UnifiedSkillsPanelHandle,
} from "@/components/skills/UnifiedSkillsPanel";
import type { InstalledSkill, SkillBackupEntry } from "@/lib/api/skills";

// REF-26: the panel's toolbar actions (zip install, update check, backup
// restore/delete, import) are pinned before it was split into parts.

const m = vi.hoisted(() => ({
  zipDialog: vi.fn(),
  installFromZip: vi.fn(),
  checkUpdates: vi.fn(),
  refetchBackups: vi.fn(),
  restoreBackup: vi.fn(),
  deleteBackup: vi.fn(),
  scanUnmanaged: vi.fn(),
  importSkills: vi.fn(),
  backups: [] as SkillBackupEntry[],
}));

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn(), info: vi.fn(), warning: vi.fn() },
}));

vi.mock("@/lib/api", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/api")>();
  return {
    ...actual,
    skillsApi: { ...actual.skillsApi, openZipFileDialog: m.zipDialog },
  };
});

vi.mock("@/hooks/useSkills", () => ({
  useInstalledSkills: () => ({ data: [], isLoading: false }),
  useSkillBackups: () => ({
    data: m.backups,
    refetch: m.refetchBackups,
    isFetching: false,
  }),
  useDeleteSkillBackup: () => ({
    mutateAsync: m.deleteBackup,
    isPending: false,
  }),
  useToggleSkillApp: () => ({ mutateAsync: vi.fn() }),
  useRestoreSkillBackup: () => ({
    mutateAsync: m.restoreBackup,
    isPending: false,
  }),
  useUninstallSkill: () => ({ mutateAsync: vi.fn() }),
  useScanUnmanagedSkills: () => ({ data: [], refetch: m.scanUnmanaged }),
  useImportSkillsFromApps: () => ({ mutateAsync: m.importSkills }),
  useInstallSkillsFromZip: () => ({ mutateAsync: m.installFromZip }),
  useCheckSkillUpdates: () => ({
    data: [],
    refetch: m.checkUpdates,
    isFetching: false,
  }),
  useUpdateSkill: () => ({ mutateAsync: vi.fn(), isPending: false }),
}));

const skill = (name: string): InstalledSkill => ({
  id: `local:${name}`,
  name,
  directory: `${name}-dir`,
  apps: { claude: true } as InstalledSkill["apps"],
  installedAt: 0,
  updatedAt: 0,
});

const backup: SkillBackupEntry = {
  backupId: "b1",
  backupPath: "/backups/b1",
  createdAt: 1_700_000_000,
  skill: { ...skill("Old Skill"), description: "kept for later" },
};

function renderPanel() {
  const ref = createRef<UnifiedSkillsPanelHandle>();
  render(
    <UnifiedSkillsPanel
      ref={ref}
      onOpenDiscovery={() => {}}
      currentApp="claude"
    />,
  );
  return ref;
}

beforeEach(() => {
  Object.values(m).forEach((v) => {
    if (typeof v === "function" && "mockReset" in v) v.mockReset();
  });
  m.backups = [];
  vi.mocked(toast.success).mockReset();
  vi.mocked(toast.error).mockReset();
  vi.mocked(toast.info).mockReset();
});

describe("UnifiedSkillsPanel actions", () => {
  it("does nothing when the zip picker is cancelled", async () => {
    m.zipDialog.mockResolvedValue(null);
    const ref = renderPanel();
    await act(async () => ref.current!.openInstallFromZip());
    expect(m.installFromZip).not.toHaveBeenCalled();
  });

  it.each([
    [[], "info", "skills.installFromZip.noSkillsFound"],
    [[skill("one")], "success", "skills.installFromZip.successSingle"],
    [
      [skill("one"), skill("two")],
      "success",
      "skills.installFromZip.successMultiple",
    ],
  ] as const)(
    "reports a zip install of %# skills",
    async (installed, kind, message) => {
      m.zipDialog.mockResolvedValue("/tmp/skills.zip");
      m.installFromZip.mockResolvedValue(installed);
      const ref = renderPanel();
      await act(async () => ref.current!.openInstallFromZip());
      expect(m.installFromZip).toHaveBeenCalledWith({
        filePath: "/tmp/skills.zip",
        currentApp: "claude",
      });
      expect(toast[kind]).toHaveBeenCalledWith(message, { closeButton: true });
    },
  );

  it("reports a failed zip install", async () => {
    m.zipDialog.mockResolvedValue("/tmp/skills.zip");
    m.installFromZip.mockRejectedValue("bad zip");
    const ref = renderPanel();
    await act(async () => ref.current!.openInstallFromZip());
    expect(toast.error).toHaveBeenCalledWith("skills.installFailed", {
      description: "bad zip",
    });
  });

  it("reports the update check result", async () => {
    m.checkUpdates.mockResolvedValueOnce({ data: [] });
    m.checkUpdates.mockResolvedValueOnce({ data: [{ id: "a" }, { id: "b" }] });
    const ref = renderPanel();

    await act(async () => ref.current!.checkUpdates());
    expect(toast.success).toHaveBeenCalledWith("skills.noUpdates", {
      closeButton: true,
    });

    await act(async () => ref.current!.checkUpdates());
    expect(toast.info).toHaveBeenCalledWith("skills.updatesFound", {
      closeButton: true,
    });
  });

  it("says so when there is nothing to import", async () => {
    m.scanUnmanaged.mockResolvedValue({ data: [] });
    const ref = renderPanel();
    await act(async () => ref.current!.openImport());
    expect(toast.success).toHaveBeenCalledWith("skills.noUnmanagedFound", {
      closeButton: true,
    });
    expect(screen.queryByText("skills.importDescription")).toBeNull();
  });

  it("lists backups and restores one", async () => {
    m.backups = [backup];
    m.restoreBackup.mockResolvedValue(skill("Old Skill"));
    const ref = renderPanel();

    await act(async () => ref.current!.openRestoreFromBackup());
    expect(m.refetchBackups).toHaveBeenCalled();
    expect(screen.getByText("Old Skill")).toBeInTheDocument();
    expect(screen.getByText("kept for later")).toBeInTheDocument();
    expect(screen.getByTitle("/backups/b1")).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "skills.restoreFromBackup.restore" }),
    );

    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith(
        "skills.restoreFromBackup.success",
        { closeButton: true },
      ),
    );
    expect(m.restoreBackup).toHaveBeenCalledWith({
      backupId: "b1",
      currentApp: "claude",
    });
  });

  it("reports a failed restore", async () => {
    m.backups = [backup];
    m.restoreBackup.mockRejectedValue("disk full");
    const ref = renderPanel();
    await act(async () => ref.current!.openRestoreFromBackup());

    fireEvent.click(
      screen.getByRole("button", { name: "skills.restoreFromBackup.restore" }),
    );

    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        "skills.restoreFromBackup.failed",
        { description: "disk full" },
      ),
    );
  });

  it("deletes a backup after confirmation", async () => {
    m.backups = [backup];
    m.deleteBackup.mockResolvedValue(undefined);
    m.refetchBackups.mockResolvedValue({ data: [] });
    const ref = renderPanel();
    await act(async () => ref.current!.openRestoreFromBackup());

    fireEvent.click(
      screen.getByRole("button", { name: "skills.restoreFromBackup.delete" }),
    );
    expect(
      await screen.findByText("skills.restoreFromBackup.deleteConfirmTitle"),
    ).toBeInTheDocument();
    const confirmButtons = screen.getAllByRole("button", {
      name: "skills.restoreFromBackup.delete",
    });
    fireEvent.click(confirmButtons[confirmButtons.length - 1]);

    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith(
        "skills.restoreFromBackup.deleteSuccess",
        { closeButton: true },
      ),
    );
    expect(m.deleteBackup).toHaveBeenCalledWith("b1");
  });
});
