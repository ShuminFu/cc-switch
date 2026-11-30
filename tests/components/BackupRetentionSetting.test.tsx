import { render, screen } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

vi.mock("@/hooks/useBackupManager", () => ({
  useBackupManager: () => ({
    backups: [],
    isLoading: false,
    create: vi.fn(),
    isCreating: false,
    restore: vi.fn(),
    isRestoring: false,
    rename: vi.fn(),
    isRenaming: false,
    remove: vi.fn(),
    isDeleting: false,
  }),
}));

import { BackupListSection } from "@/components/settings/BackupListSection";

describe("backup retention setting (CCS-610)", () => {
  useEnLocale(["settings.backupManager.retainLabel"]);
  it("is one setting that says it covers every backup store", () => {
    // The section also shows the scheduled-backup status (CCS-721), which
    // is a query.
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <BackupListSection backupRetainCount={5} onSettingsChange={vi.fn()} />
      </QueryClientProvider>,
    );
    expect(screen.getAllByText("Backup Retention")).toHaveLength(1);
    expect(screen.getByTestId("backup-retain-hint")).toHaveTextContent(
      "settings.backupManager.retainHint",
    );
  });
});
