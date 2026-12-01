import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { BackupListSection } from "@/components/settings/BackupListSection";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn(), info: vi.fn() },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && "version" in opts ? `${key}:${String(opts.version)}` : key,
  }),
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: any) => (open ? <div>{children}</div> : null),
  DialogContent: ({ children }: any) => <div>{children}</div>,
  DialogDescription: ({ children }: any) => <div>{children}</div>,
  DialogFooter: ({ children }: any) => <div>{children}</div>,
  DialogHeader: ({ children }: any) => <div>{children}</div>,
  DialogTitle: ({ children }: any) => <h2>{children}</h2>,
}));

const { managerMock, apiMock } = vi.hoisted(() => ({
  managerMock: {
    setMeta: vi.fn(),
    restore: vi.fn(),
  },
  apiMock: { getContentSummary: vi.fn() },
}));

const backups = [
  {
    filename: "db_backup_20260101_120000.db",
    sizeBytes: 2048,
    createdAt: "2026-01-01T12:00:00Z",
    pinned: false,
    note: "before upgrade",
    rotates: true,
    schemaVersion: 19,
    containsLogs: true,
    summary: {
      providers: 2,
      mcpServers: 1,
      prompts: 0,
      skills: 0,
      profiles: 0,
    },
  },
];

vi.mock("@/hooks/useBackupManager", () => ({
  useBackupManager: () => ({
    backups,
    isLoading: false,
    create: vi.fn(),
    isCreating: false,
    restore: managerMock.restore,
    isRestoring: false,
    rename: vi.fn(),
    isRenaming: false,
    remove: vi.fn(),
    isDeleting: false,
    setMeta: managerMock.setMeta,
    isSavingMeta: false,
  }),
}));

vi.mock("@/lib/api/settings", () => ({ backupsApi: apiMock }));

function renderSection() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <BackupListSection onSettingsChange={vi.fn()} />
    </QueryClientProvider>,
  );
}

describe("BackupListSection (DB-F1)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    managerMock.setMeta.mockResolvedValue(undefined);
    apiMock.getContentSummary.mockResolvedValue({
      providers: 5,
      mcpServers: 1,
      prompts: 0,
      skills: 0,
      profiles: 0,
    });
  });

  it("shows note, schema version and the logs badge", () => {
    renderSection();
    expect(screen.getByText("before upgrade")).toBeInTheDocument();
    expect(
      screen.getByText("settings.backupManager.logsTag"),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/settings\.backupManager\.schemaVersion:19/),
    ).toBeInTheDocument();
  });

  it("pins a backup keeping its note", async () => {
    renderSection();
    fireEvent.click(screen.getByLabelText("settings.backupManager.pin"));
    await waitFor(() =>
      expect(managerMock.setMeta).toHaveBeenCalledWith({
        filename: "db_backup_20260101_120000.db",
        pinned: true,
        note: "before upgrade",
      }),
    );
  });

  it("compares counts before restoring and warns about removals", async () => {
    renderSection();
    fireEvent.click(screen.getByText("settings.backupManager.restore"));
    expect(
      await screen.findByTestId("content-summary-diff"),
    ).toBeInTheDocument();
    expect(await screen.findByText("-3")).toBeInTheDocument();
    expect(
      screen.getByText("settings.backupManager.restoreLosesItems"),
    ).toBeInTheDocument();
  });
});
