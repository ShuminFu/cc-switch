import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { CodexMigrationBackupsSection } from "@/components/settings/CodexMigrationBackupsSection";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn(), info: vi.fn() },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("@/components/ConfirmDialog", () => ({
  ConfirmDialog: ({ isOpen, message, onConfirm }: any) =>
    isOpen ? (
      <div>
        <p>{message}</p>
        <button onClick={() => onConfirm(false)}>confirm</button>
      </div>
    ) : null,
}));

const { apiMock } = vi.hoisted(() => ({
  apiMock: {
    listCodexMigrationBackups: vi.fn(),
    deleteCodexMigrationBackup: vi.fn(),
  },
}));

vi.mock("@/lib/api/settings", () => ({ backupsApi: apiMock }));

function renderSection() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <CodexMigrationBackupsSection />
    </QueryClientProvider>,
  );
}

describe("CodexMigrationBackupsSection", () => {
  beforeEach(() => {
    apiMock.listCodexMigrationBackups.mockReset();
    apiMock.deleteCodexMigrationBackup.mockReset();
  });

  it("renders nothing without backups", async () => {
    apiMock.listCodexMigrationBackups.mockResolvedValue([]);
    const { container } = renderSection();
    await waitFor(() =>
      expect(apiMock.listCodexMigrationBackups).toHaveBeenCalled(),
    );
    expect(container).toBeEmptyDOMElement();
  });

  it("lists backups and deletes one after a ledger warning", async () => {
    apiMock.listCodexMigrationBackups.mockResolvedValue([
      {
        migration: "codex-official-history-unify-v1",
        name: "20260202_120000",
        sizeBytes: 2048,
        fileCount: 3,
        restoreLedger: true,
      },
    ]);
    apiMock.deleteCodexMigrationBackup.mockResolvedValue(undefined);
    renderSection();

    expect(await screen.findByText("20260202_120000")).toBeInTheDocument();
    fireEvent.click(screen.getByLabelText("common.delete"));
    expect(
      screen.getByText("settings.codexMigrationBackups.confirmLedger"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByText("confirm"));
    await waitFor(() =>
      expect(apiMock.deleteCodexMigrationBackup).toHaveBeenCalledWith(
        "codex-official-history-unify-v1",
        "20260202_120000",
      ),
    );
  });
});
