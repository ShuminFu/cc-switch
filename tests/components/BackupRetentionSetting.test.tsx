import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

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
  it("is one setting that says it covers every backup store", () => {
    render(
      <BackupListSection backupRetainCount={5} onSettingsChange={vi.fn()} />,
    );
    expect(screen.getAllByText("Backup Retention")).toHaveLength(1);
    expect(screen.getByTestId("backup-retain-hint")).toHaveTextContent(
      "settings.backupManager.retainHint",
    );
  });
});
