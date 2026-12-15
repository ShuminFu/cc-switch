import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import i18n from "i18next";
import { describe, expect, it, vi, beforeEach, afterEach } from "vitest";
import { BackupListSection } from "@/components/settings/BackupListSection";
import { CommandError } from "@/lib/api/invoke";
import en from "@/i18n/locales/en.json";

const restoreMock = vi.fn();
const renameMock = vi.fn();
const toastSuccessMock = vi.fn();
const toastWarningMock = vi.fn();
const toastErrorMock = vi.fn();
const toastInfoMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    info: (...args: unknown[]) => toastInfoMock(...args),
  },
}));

vi.mock("@/hooks/useBackupManager", () => ({
  useBackupManager: () => ({
    backups: [
      {
        filename: "db_backup_20250101_120000.db",
        sizeBytes: 2048,
        createdAt: "2025-01-01T12:00:00Z",
      },
    ],
    isLoading: false,
    create: vi.fn(),
    isCreating: false,
    restore: restoreMock,
    isRestoring: false,
    rename: renameMock,
    isRenaming: false,
    remove: vi.fn(),
    isDeleting: false,
  }),
}));

async function confirmRestore() {
  render(<BackupListSection onSettingsChange={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: /restore/i }));
  const buttons = await screen.findAllByRole("button", { name: /restore/i });
  fireEvent.click(buttons[buttons.length - 1]);
}

describe("BackupListSection restore toasts", () => {
  beforeEach(() => {
    restoreMock.mockReset();
    toastSuccessMock.mockReset();
    toastWarningMock.mockReset();
    toastErrorMock.mockReset();
    toastInfoMock.mockReset();
  });

  it("shows a warning toast when the live sync after restore failed", async () => {
    restoreMock.mockResolvedValue({
      success: true,
      safetyBackupId: "db_backup_x",
      warning: "Post-operation synchronization failed: boom",
    });
    await confirmRestore();

    await waitFor(() => expect(toastWarningMock).toHaveBeenCalledTimes(1));
    expect(toastWarningMock.mock.calls[0][1]).toMatchObject({
      description: expect.stringContaining("boom"),
    });
    expect(toastSuccessMock).not.toHaveBeenCalled();
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  // CCS-205 follow-up: backups without removals mean every removal failed;
  // only the warning can tell the user where the previous files went.
  it("lists the backups in the warning when every removal failed", async () => {
    restoreMock.mockResolvedValue({
      success: true,
      safetyBackupId: "db_backup_x",
      warning: "Post-operation synchronization failed: MCP fetch: denied",
      liveCleanup: {
        mcpServers: [],
        providers: {},
        backups: ["/home/u/.cc-switch/backups/claude/claude_1.json"],
      },
    });
    await confirmRestore();

    await waitFor(() => expect(toastWarningMock).toHaveBeenCalledTimes(1));
    const description = toastWarningMock.mock.calls[0][1].description as string;
    expect(description).toContain("MCP fetch: denied");
    expect(description).toContain("settings.liveCleanup.backups");
    expect(toastInfoMock).not.toHaveBeenCalled();
    expect(toastSuccessMock).not.toHaveBeenCalled();
  });

  it("shows a success toast with the safety backup id otherwise", async () => {
    restoreMock.mockResolvedValue({
      success: true,
      safetyBackupId: "db_backup_x",
    });
    await confirmRestore();

    await waitFor(() => expect(toastSuccessMock).toHaveBeenCalledTimes(1));
    expect(toastSuccessMock.mock.calls[0][1]).toMatchObject({
      description: expect.stringContaining("db_backup_x"),
    });
    expect(toastWarningMock).not.toHaveBeenCalled();
    expect(toastInfoMock).not.toHaveBeenCalled();
  });

  it("lists the entries the restore removed from the live configs (CCS-205)", async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
    restoreMock.mockResolvedValue({
      success: true,
      safetyBackupId: "db_backup_x",
      liveCleanup: {
        mcpServers: ["newer-mcp"],
        providers: { opencode: ["newer-oc"] },
        backups: ["/home/u/.cc-switch/backups/claude/claude_1.json"],
      },
    });
    await confirmRestore();

    await waitFor(() => expect(toastInfoMock).toHaveBeenCalledTimes(1));
    const description = toastInfoMock.mock.calls[0][1].description as string;
    expect(description).toContain("newer-mcp");
    expect(description).toContain("opencode/newer-oc");
    expect(description).toContain("claude_1.json");
    expect(toastInfoMock.mock.calls[0][0]).toBe(en.settings.liveCleanup.title);
    expect(toastSuccessMock).toHaveBeenCalledTimes(1);
    await i18n.changeLanguage("zh");
  });
});

describe("BackupListSection rename errors (CCS-210)", () => {
  beforeEach(async () => {
    renameMock.mockReset();
    toastErrorMock.mockReset();
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  afterEach(async () => {
    await i18n.changeLanguage("zh");
  });

  it("translates the invalid-name error and lists the refused characters", async () => {
    const chars = '< > : " / \\ | ? *';
    renameMock.mockRejectedValue(
      new CommandError("rename_db_backup", "Invalid backup name", {
        cause: {
          code: "localized",
          key: "settings.backupManager.invalidFileName",
          params: { chars },
          message: "Invalid backup name",
        },
      }),
    );
    render(<BackupListSection onSettingsChange={() => {}} />);
    fireEvent.click(screen.getByTitle("Rename"));
    const input = screen.getByPlaceholderText("Enter new name");
    fireEvent.change(input, { target: { value: "C:old" } });
    fireEvent.keyDown(input, { key: "Enter" });

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    expect(renameMock).toHaveBeenCalledWith({
      oldFilename: "db_backup_20250101_120000.db",
      newName: "C:old",
    });
    const message = toastErrorMock.mock.calls[0][0] as string;
    expect(message).toContain("Invalid backup name: it must not contain");
    expect(message).toContain(chars);
  });
});

describe("BackupListSection rename ignores IME Enter (CCS-277)", () => {
  beforeEach(() => {
    renameMock.mockReset();
    renameMock.mockResolvedValue(undefined);
  });

  const startRename = () => {
    render(<BackupListSection onSettingsChange={() => {}} />);
    fireEvent.click(screen.getByTitle("Rename"));
    return screen.getByPlaceholderText("Enter new name");
  };

  it("does not rename on the Enter that commits an IME candidate", () => {
    const input = startRename();
    fireEvent.change(input, { target: { value: "夜間" } });

    fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    fireEvent.keyDown(input, { key: "Enter", keyCode: 229 });

    expect(renameMock).not.toHaveBeenCalled();
  });

  it("renames on a plain Enter", async () => {
    const input = startRename();
    fireEvent.change(input, { target: { value: "nightly" } });

    fireEvent.keyDown(input, { key: "Enter" });

    await waitFor(() =>
      expect(renameMock).toHaveBeenCalledWith({
        oldFilename: "db_backup_20250101_120000.db",
        newName: "nightly",
      }),
    );
  });
});
