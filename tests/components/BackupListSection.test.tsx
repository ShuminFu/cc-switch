import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { BackupListSection } from "@/components/settings/BackupListSection";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastWarningMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    warning: (...args: unknown[]) => toastWarningMock(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

vi.mock("@/components/ui/select", () => ({
  Select: ({ children }: any) => <div>{children}</div>,
  SelectTrigger: ({ children }: any) => <>{children}</>,
  SelectValue: () => null,
  SelectContent: ({ children }: any) => <>{children}</>,
  SelectItem: ({ children }: any) => <>{children}</>,
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: any) =>
    open ? <div data-testid="dialog">{children}</div> : null,
  DialogContent: ({ children }: any) => <div>{children}</div>,
  DialogDescription: ({ children }: any) => <div>{children}</div>,
  DialogFooter: ({ children }: any) => <div>{children}</div>,
  DialogHeader: ({ children }: any) => <div>{children}</div>,
  DialogTitle: ({ children }: any) => <h2>{children}</h2>,
}));

const { backupsApiMock, providersApiMock } = vi.hoisted(() => ({
  backupsApiMock: {
    listDbBackups: vi.fn(),
    createDbBackup: vi.fn(),
    restoreDbBackup: vi.fn(),
    renameDbBackup: vi.fn(),
    deleteDbBackup: vi.fn(),
  },
  providersApiMock: {
    updateTrayMenu: vi.fn(),
  },
}));

vi.mock("@/lib/api", () => ({
  backupsApi: backupsApiMock,
  providersApi: providersApiMock,
}));

const BACKUP_FILENAME = "db_backup_20260101_120000.db";

function renderSection() {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  });
  return render(
    <QueryClientProvider client={client}>
      <BackupListSection onSettingsChange={vi.fn()} />
    </QueryClientProvider>,
  );
}

async function confirmRestore() {
  renderSection();
  // The row's restore button opens the confirmation dialog.
  const rowButton = await screen.findByRole("button", {
    name: /settings\.backupManager\.restore$/,
  });
  fireEvent.click(rowButton);

  const dialog = await screen.findByTestId("dialog");
  expect(dialog).toHaveTextContent("settings.backupManager.confirmMessage");
  const confirmButtons = screen.getAllByRole("button", {
    name: /settings\.backupManager\.restore$/,
  });
  fireEvent.click(confirmButtons[confirmButtons.length - 1]);
  await waitFor(() =>
    expect(backupsApiMock.restoreDbBackup).toHaveBeenCalledWith(
      BACKUP_FILENAME,
    ),
  );
}

describe("BackupListSection restore", () => {
  beforeEach(() => {
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    toastWarningMock.mockReset();
    Object.values(backupsApiMock).forEach((mock) => mock.mockReset());
    providersApiMock.updateTrayMenu.mockReset();

    backupsApiMock.listDbBackups.mockResolvedValue([
      {
        filename: BACKUP_FILENAME,
        sizeBytes: 2048,
        createdAt: "2026-01-01T12:00:00Z",
      },
    ]);
    providersApiMock.updateTrayMenu.mockResolvedValue(true);
  });

  it("shows the success toast with the safety backup id", async () => {
    backupsApiMock.restoreDbBackup.mockResolvedValue({
      backupId: "db_backup_safety",
    });

    await confirmRestore();

    await waitFor(() => expect(toastSuccessMock).toHaveBeenCalledTimes(1));
    const [title, options] = toastSuccessMock.mock.calls[0];
    expect(title).toBe("settings.backupManager.restoreSuccess");
    expect(options.description).toContain("db_backup_safety");
    expect(toastWarningMock).not.toHaveBeenCalled();
    expect(toastErrorMock).not.toHaveBeenCalled();
    await waitFor(() =>
      expect(providersApiMock.updateTrayMenu).toHaveBeenCalledTimes(1),
    );
  });

  it("also shows a warning toast when the post-restore sync failed", async () => {
    backupsApiMock.restoreDbBackup.mockResolvedValue({
      backupId: "db_backup_safety",
      warning: "Post-operation synchronization failed: boom",
    });

    await confirmRestore();

    await waitFor(() => expect(toastWarningMock).toHaveBeenCalledTimes(1));
    expect(toastSuccessMock).toHaveBeenCalledTimes(1);
    const [title, options] = toastWarningMock.mock.calls[0];
    expect(title).toBe("settings.backupManager.restorePartialSuccess");
    expect(options.description).toBe(
      "Post-operation synchronization failed: boom",
    );
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  it("keeps the success toast when the tray refresh fails", async () => {
    const consoleError = vi
      .spyOn(console, "error")
      .mockImplementation(() => undefined);
    backupsApiMock.restoreDbBackup.mockResolvedValue({
      backupId: "db_backup_safety",
    });
    providersApiMock.updateTrayMenu.mockRejectedValue(new Error("no tray"));

    await confirmRestore();

    await waitFor(() => expect(toastSuccessMock).toHaveBeenCalledTimes(1));
    expect(toastErrorMock).not.toHaveBeenCalled();
    consoleError.mockRestore();
  });

  it("shows the error toast when the restore is rejected", async () => {
    backupsApiMock.restoreDbBackup.mockRejectedValue(
      new Error("Invalid backup filename"),
    );

    await confirmRestore();

    await waitFor(() => expect(toastErrorMock).toHaveBeenCalledTimes(1));
    expect(toastErrorMock.mock.calls[0][0]).toContain(
      "Invalid backup filename",
    );
    expect(toastSuccessMock).not.toHaveBeenCalled();
    expect(toastWarningMock).not.toHaveBeenCalled();
    expect(providersApiMock.updateTrayMenu).not.toHaveBeenCalled();
  });
});
