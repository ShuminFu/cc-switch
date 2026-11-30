import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import i18n from "i18next";
import en from "@/i18n/locales/en.json";

const status = vi.fn();
const restoreLatestBackup = vi.fn();
const exportReadable = vi.fn();
const startFresh = vi.fn();
const restart = vi.fn();
const saveFileDialog = vi.fn();

vi.mock("@/lib/api/dbIntegrity", () => ({
  dbIntegrityApi: {
    status: () => status(),
    check: vi.fn(),
    restoreLatestBackup: () => restoreLatestBackup(),
    exportReadable: (p: string) => exportReadable(p),
    startFresh: () => startFresh(),
  },
}));
vi.mock("@/lib/api/settings", () => ({
  settingsApi: {
    restart: () => restart(),
    saveFileDialog: (n: string) => saveFileDialog(n),
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(() => Promise.resolve(() => undefined)),
}));

import { DatabaseIntegrityDialog } from "@/components/DatabaseIntegrityDialog";

const damaged = {
  ok: false,
  problems: ["Tree 2 page 31: btreeInitPage() returns error code 11"],
  latestBackup: "db_backup_20261130_101010.db",
};

describe("SR-05: database integrity dialog", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  it("stays hidden when the database is healthy", async () => {
    status.mockResolvedValue({ ok: true, problems: [], latestBackup: null });
    render(<DatabaseIntegrityDialog />);
    await waitFor(() => expect(status).toHaveBeenCalled());
    expect(screen.queryByTestId("db-integrity-dialog")).toBeNull();
  });

  it("offers restore, export and start fresh for a damaged database", async () => {
    status.mockResolvedValue(damaged);
    restoreLatestBackup.mockResolvedValue(damaged.latestBackup);
    saveFileDialog.mockResolvedValue("/tmp/out.sql");
    exportReadable.mockResolvedValue({
      path: "/tmp/out.sql",
      tables: 3,
      rows: 42,
      skipped: ["usage (partially)"],
    });
    startFresh.mockResolvedValue("/x/backups/corrupt.db.bak");
    render(<DatabaseIntegrityDialog />);

    expect(await screen.findByText("The database is damaged")).toBeTruthy();
    expect(screen.getByText(/btreeInitPage/)).toBeTruthy();
    expect(
      screen.getByText(`Latest healthy backup: ${damaged.latestBackup}`),
    ).toBeTruthy();

    fireEvent.click(screen.getByText("Export readable data"));
    await waitFor(() =>
      expect(exportReadable).toHaveBeenCalledWith("/tmp/out.sql"),
    );

    // Start fresh asks for confirmation first.
    fireEvent.click(screen.getByText("Start fresh"));
    expect(startFresh).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByText("Confirm: start fresh"));
    await waitFor(() => expect(startFresh).toHaveBeenCalled());
    await waitFor(() => expect(restart).toHaveBeenCalledTimes(1));

    fireEvent.click(screen.getByText("Restore latest backup"));
    await waitFor(() => expect(restoreLatestBackup).toHaveBeenCalled());
    await waitFor(() => expect(restart).toHaveBeenCalledTimes(2));
  });

  it("disables restore when no healthy backup exists", async () => {
    status.mockResolvedValue({ ...damaged, latestBackup: null });
    render(<DatabaseIntegrityDialog />);
    expect(
      await screen.findByText("No healthy backup was found."),
    ).toBeTruthy();
    const button = screen
      .getByText("Restore latest backup")
      .closest("button") as HTMLButtonElement;
    expect(button.disabled).toBe(true);
  });
});
