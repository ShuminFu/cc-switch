import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import UnifiedSkillsPanel from "@/components/skills/UnifiedSkillsPanel";
import type { InstalledSkill } from "@/lib/api/skills";

// FIX-08: non-fatal backend warnings from uninstall / update reach the user.

const uninstallMock = vi.fn();
const updateMock = vi.fn();

const skill: InstalledSkill = {
  id: "local:demo",
  name: "Demo Skill",
  directory: "demo",
  apps: {
    claude: true,
    codex: true,
    gemini: false,
    opencode: false,
    openclaw: false,
    hermes: false,
    grokbuild: false,
  } as InstalledSkill["apps"],
  installedAt: 0,
  updatedAt: 0,
};

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

vi.mock("@/hooks/useSkills", () => ({
  useInstalledSkills: () => ({ data: [skill], isLoading: false }),
  useSkillBackups: () => ({ data: [], refetch: vi.fn(), isFetching: false }),
  useDeleteSkillBackup: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useToggleSkillApp: () => ({ mutateAsync: vi.fn() }),
  useRestoreSkillBackup: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useUninstallSkill: () => ({ mutateAsync: uninstallMock }),
  useScanUnmanagedSkills: () => ({ data: [], refetch: vi.fn() }),
  useImportSkillsFromApps: () => ({ mutateAsync: vi.fn() }),
  useInstallSkillsFromZip: () => ({ mutateAsync: vi.fn() }),
  useCheckSkillUpdates: () => ({
    data: [{ id: skill.id, name: skill.name }],
    refetch: vi.fn(),
    isFetching: false,
  }),
  useUpdateSkill: () => ({ mutateAsync: updateMock, isPending: false }),
}));

const renderPanel = () =>
  render(<UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />);

describe("UnifiedSkillsPanel warnings (FIX-08)", () => {
  beforeEach(() => {
    uninstallMock.mockReset();
    updateMock.mockReset();
  });

  it("shows uninstall warnings instead of a clean success", async () => {
    uninstallMock.mockResolvedValue({
      backupPath: "/backups/demo",
      warnings: ["Failed to remove demo from codex: permission denied"],
    });
    renderPanel();

    fireEvent.click(screen.getByTitle("skills.uninstall"));
    fireEvent.click(
      await screen.findByRole("button", { name: "common.confirm" }),
    );

    await waitFor(() => expect(toast.warning).toHaveBeenCalledTimes(1));
    const [title, options] = vi.mocked(toast.warning).mock.calls[0];
    expect(title).toBe("skills.uninstallWithWarnings");
    expect(String(options?.description)).toContain(
      "Failed to remove demo from codex: permission denied",
    );
    expect(String(options?.description)).toContain("skills.backup.location");
    expect(toast.success).not.toHaveBeenCalled();
  });

  it("keeps the success toast when uninstall has no warnings", async () => {
    uninstallMock.mockResolvedValue({});
    renderPanel();

    fireEvent.click(screen.getByTitle("skills.uninstall"));
    fireEvent.click(
      await screen.findByRole("button", { name: "common.confirm" }),
    );

    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith(
        "skills.uninstallSuccess",
        expect.anything(),
      ),
    );
    expect(toast.warning).not.toHaveBeenCalled();
  });

  it("shows update sync warnings", async () => {
    updateMock.mockResolvedValue({
      ...skill,
      warnings: ["Failed to sync demo to claude: disk full"],
    });
    renderPanel();

    fireEvent.click(screen.getByTitle("skills.update"));

    await waitFor(() => expect(toast.warning).toHaveBeenCalledTimes(1));
    const [title, options] = vi.mocked(toast.warning).mock.calls[0];
    expect(title).toBe("skills.updateWithWarnings");
    expect(options?.description).toBe(
      "Failed to sync demo to claude: disk full",
    );
    expect(toast.success).not.toHaveBeenCalled();
  });
});
