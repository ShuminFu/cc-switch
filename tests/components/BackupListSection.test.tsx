import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { BackupListSection } from "@/components/settings/BackupListSection";

const restoreMock = vi.fn();
const toastSuccessMock = vi.fn();
const toastWarningMock = vi.fn();
const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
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
    rename: vi.fn(),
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
  });
});
