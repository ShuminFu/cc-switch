import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { BackupListSection } from "@/components/settings/BackupListSection";

const manager = vi.hoisted(() => ({
  backups: [] as { filename: string; sizeBytes: number; createdAt: string }[],
  isLoading: false,
  create: vi.fn(),
  isCreating: false,
  restore: vi.fn(),
  isRestoring: false,
  rename: vi.fn(),
  isRenaming: false,
  remove: vi.fn(),
  isDeleting: false,
}));
const toastSuccess = vi.fn();
const toastError = vi.fn();

vi.mock("@/hooks/useBackupManager", () => ({
  useBackupManager: () => manager,
}));
vi.mock("@/components/ui/select", () => import("../utils/nativeSelectMock"));

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccess(...args),
    error: (...args: unknown[]) => toastError(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

function renderSection(onSettingsChange = vi.fn()) {
  render(
    <BackupListSection
      backupIntervalHours={24}
      backupRetainCount={10}
      onSettingsChange={onSettingsChange}
    />,
  );
  return { onSettingsChange };
}

const rowOf = (text: string) =>
  screen.getByText(text).closest("div.flex.items-center") as HTMLElement;

describe("BackupListSection", () => {
  beforeEach(() => {
    manager.backups = [
      {
        filename: "db_backup_20260102_030405.db",
        sizeBytes: 2048,
        createdAt: "2026-01-02T03:04:05Z",
      },
      { filename: "before-upgrade.db", sizeBytes: 512, createdAt: "x" },
    ];
    manager.create.mockReset().mockResolvedValue("new.db");
    manager.restore.mockReset().mockResolvedValue("safety.db");
    manager.rename.mockReset().mockResolvedValue("renamed.db");
    manager.remove.mockReset().mockResolvedValue(undefined);
  });

  it("lists backups with friendly names and sizes", () => {
    renderSection();
    expect(screen.getByText("2026-01-02 03:04:05")).toBeInTheDocument();
    expect(screen.getByText("before-upgrade")).toBeInTheDocument();
    expect(screen.getByText(/2\.0 KB/)).toBeInTheDocument();
    expect(screen.getByText(/512 B/)).toBeInTheDocument();
  });

  it("shows the empty state", () => {
    manager.backups = [];
    renderSection();
    expect(
      screen.getByText("settings.backupManager.empty"),
    ).toBeInTheDocument();
  });

  it("changes the backup policy", async () => {
    const user = userEvent.setup();
    const { onSettingsChange } = renderSection();
    const [interval, retain] = screen.getAllByRole("combobox");

    await user.selectOptions(interval, "168");
    expect(onSettingsChange).toHaveBeenCalledWith({ backupIntervalHours: 168 });

    await user.selectOptions(retain, "5");
    expect(onSettingsChange).toHaveBeenCalledWith({ backupRetainCount: 5 });
  });

  it("creates a backup and reports failures", async () => {
    const user = userEvent.setup();
    renderSection();
    const createButton = screen.getByRole("button", {
      name: /settings.backupManager.createBackup/,
    });

    await user.click(createButton);
    expect(manager.create).toHaveBeenCalled();
    expect(toastSuccess).toHaveBeenCalledWith(
      "settings.backupManager.createSuccess",
    );

    manager.create.mockRejectedValueOnce(new Error("disk full"));
    await user.click(createButton);
    await waitFor(() =>
      expect(toastError).toHaveBeenCalledWith(
        expect.stringContaining("disk full"),
      ),
    );
  });

  it("restores a backup after confirmation and shows the safety backup", async () => {
    const user = userEvent.setup();
    renderSection();

    await user.click(
      within(rowOf("before-upgrade")).getByRole("button", {
        name: /settings.backupManager.restore/,
      }),
    );
    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText("settings.backupManager.confirmTitle"),
    ).toBeInTheDocument();

    await user.click(
      within(dialog).getByRole("button", {
        name: "settings.backupManager.restore",
      }),
    );

    await waitFor(() =>
      expect(manager.restore).toHaveBeenCalledWith("before-upgrade.db"),
    );
    expect(toastSuccess).toHaveBeenCalledWith(
      "settings.backupManager.restoreSuccess",
      expect.objectContaining({
        description: "settings.backupManager.safetyBackupId: safety.db",
      }),
    );
  });

  it("renames a backup inline", async () => {
    const user = userEvent.setup();
    renderSection();

    await user.click(
      within(rowOf("2026-01-02 03:04:05")).getByRole("button", {
        name: "settings.backupManager.rename",
      }),
    );
    const input = screen.getByDisplayValue("2026-01-02 03:04:05");
    await user.clear(input);
    await user.type(input, "  pre-release  ");
    await user.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() =>
      expect(manager.rename).toHaveBeenCalledWith({
        oldFilename: "db_backup_20260102_030405.db",
        newName: "pre-release",
      }),
    );
    expect(toastSuccess).toHaveBeenCalledWith(
      "settings.backupManager.renameSuccess",
    );
  });

  it("deletes a backup after confirmation and surfaces errors", async () => {
    manager.remove.mockRejectedValueOnce(new Error("in use"));
    const user = userEvent.setup();
    renderSection();

    await user.click(
      within(rowOf("before-upgrade")).getByRole("button", {
        name: "settings.backupManager.delete",
      }),
    );
    const dialog = await screen.findByRole("dialog");
    await user.click(
      within(dialog).getByRole("button", {
        name: "settings.backupManager.delete",
      }),
    );

    await waitFor(() =>
      expect(manager.remove).toHaveBeenCalledWith("before-upgrade.db"),
    );
    expect(toastError).toHaveBeenCalledWith("in use");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });
});
