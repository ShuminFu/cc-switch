// QA-09: backup list behaviour — restore (with the safety backup id), create,
// rename, delete and the backup policy selects.
import { QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { BackupEntry } from "@/lib/api/settings";
import { BackupListSection } from "@/components/settings/BackupListSection";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const { toastMock } = vi.hoisted(() => ({
  toastMock: { success: vi.fn(), error: vi.fn() },
}));
vi.mock("sonner", () => ({ toast: toastMock }));

const TAURI = "http://tauri.local";
let backups: BackupEntry[];
let calls: Array<{ cmd: string; body: Record<string, unknown> }>;
const failures = new Map<string, string>();

function mockBackend() {
  const handler = (
    cmd: string,
    run: (body: Record<string, unknown>) => unknown,
  ) =>
    http.post(`${TAURI}/${cmd}`, async ({ request }) => {
      const body = (await request.json()) as Record<string, unknown>;
      calls.push({ cmd, body });
      const failure = failures.get(cmd);
      if (failure) return new HttpResponse(failure, { status: 500 });
      return HttpResponse.json(run(body) ?? null);
    });
  server.use(
    handler("list_db_backups", () => backups),
    handler("check_backup_secret_references", () => 0),
    handler("restore_db_backup", () => "db_backup_safety_001.db"),
    handler("create_db_backup", () => {
      backups = [
        {
          filename: "db_backup_20250102_030405.db",
          sizeBytes: 2048,
          createdAt: "2025-01-02T03:04:05Z",
        },
        ...backups,
      ];
      return "db_backup_20250102_030405.db";
    }),
    handler("rename_db_backup", ({ oldFilename, newName }) => {
      backups = backups.map((b) =>
        b.filename === oldFilename ? { ...b, filename: `${newName}.db` } : b,
      );
      return `${newName}.db`;
    }),
    handler("delete_db_backup", ({ filename }) => {
      backups = backups.filter((b) => b.filename !== filename);
    }),
  );
}

const called = (cmd: string) => calls.filter((c) => c.cmd === cmd);

function renderSection(
  props: Partial<Parameters<typeof BackupListSection>[0]> = {},
) {
  const onSettingsChange = vi.fn();
  render(
    <QueryClientProvider client={createTestQueryClient()}>
      <BackupListSection onSettingsChange={onSettingsChange} {...props} />
    </QueryClientProvider>,
  );
  return onSettingsChange;
}

describe("BackupListSection (QA-09)", () => {
  beforeEach(() => {
    Element.prototype.scrollIntoView ??= vi.fn();
    backups = [
      {
        filename: "db_backup_20250101_120000.db",
        sizeBytes: 512,
        createdAt: "2025-01-01T12:00:00Z",
      },
      {
        filename: "before-upgrade.db",
        sizeBytes: 3 * 1024 * 1024,
        createdAt: "2024-12-31T00:00:00Z",
      },
    ];
    calls = [];
    failures.clear();
    mockBackend();
  });

  it("lists backups with readable names and sizes", async () => {
    renderSection();
    expect(await screen.findByText("2025-01-01 12:00:00")).toBeInTheDocument();
    expect(screen.getByText("before-upgrade")).toBeInTheDocument();
    expect(screen.getByText(/512 B/)).toBeInTheDocument();
    expect(screen.getByText(/3\.0 MB/)).toBeInTheDocument();
  });

  it("shows the empty state", async () => {
    backups = [];
    renderSection();
    expect(
      await screen.findByText("settings.backupManager.empty"),
    ).toBeInTheDocument();
  });

  it("restores a backup after confirmation and reports the safety backup", async () => {
    renderSection();
    await screen.findByText("before-upgrade");
    const restoreButtons = screen.getAllByRole("button", {
      name: "settings.backupManager.restore",
    });
    fireEvent.click(restoreButtons[1]);

    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText("settings.backupManager.confirmTitle"),
    ).toBeInTheDocument();
    // Nothing is restored until the user confirms.
    expect(called("restore_db_backup")).toHaveLength(0);

    fireEvent.click(
      within(dialog).getByRole("button", {
        name: "settings.backupManager.restore",
      }),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "settings.backupManager.restoreSuccess",
        expect.objectContaining({
          description:
            "settings.backupManager.safetyBackupId: db_backup_safety_001.db",
        }),
      ),
    );
    expect(called("restore_db_backup")[0].body).toEqual({
      filename: "before-upgrade.db",
    });
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
  });

  it("keeps the dialog open and shows the backend error when restore fails", async () => {
    failures.set(
      "restore_db_backup",
      "backup is corrupt: integrity_check failed",
    );
    renderSection();
    await screen.findByText("before-upgrade");
    fireEvent.click(
      screen.getAllByRole("button", {
        name: "settings.backupManager.restore",
      })[0],
    );
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(
      within(dialog).getByRole("button", {
        name: "settings.backupManager.restore",
      }),
    );
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "backup is corrupt: integrity_check failed",
      ),
    );
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(toastMock.success).not.toHaveBeenCalled();
  });

  it("cancels a restore", async () => {
    renderSection();
    await screen.findByText("before-upgrade");
    fireEvent.click(
      screen.getAllByRole("button", {
        name: "settings.backupManager.restore",
      })[0],
    );
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.cancel" }),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(called("restore_db_backup")).toHaveLength(0);
  });

  it("creates a backup and shows it", async () => {
    renderSection();
    await screen.findByText("before-upgrade");
    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.backupManager.createBackup",
      }),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "settings.backupManager.createSuccess",
      ),
    );
    expect(await screen.findByText("2025-01-02 03:04:05")).toBeInTheDocument();
  });

  it("reports a failed backup creation", async () => {
    failures.set("create_db_backup", "disk full");
    renderSection();
    await screen.findByText("before-upgrade");
    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.backupManager.createBackup",
      }),
    );
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("disk full"),
    );
  });

  it("renames a backup with Enter and cancels with Escape", async () => {
    renderSection();
    await screen.findByText("2025-01-01 12:00:00");
    const renameButtons = screen.getAllByRole("button", {
      name: "settings.backupManager.rename",
    });

    fireEvent.click(renameButtons[1]);
    const input = screen.getByPlaceholderText(
      "settings.backupManager.namePlaceholder",
    );
    expect(input).toHaveValue("before-upgrade");
    fireEvent.keyDown(input, { key: "Escape" });
    expect(
      screen.queryByPlaceholderText("settings.backupManager.namePlaceholder"),
    ).not.toBeInTheDocument();

    fireEvent.click(renameButtons[0]);
    const input2 = screen.getByPlaceholderText(
      "settings.backupManager.namePlaceholder",
    );
    expect(input2).toHaveValue("2025-01-01 12:00:00");
    fireEvent.change(input2, { target: { value: "  pre-migration  " } });
    fireEvent.keyDown(input2, { key: "Enter" });

    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "settings.backupManager.renameSuccess",
      ),
    );
    expect(called("rename_db_backup")[0].body).toEqual({
      oldFilename: "db_backup_20250101_120000.db",
      newName: "pre-migration",
    });
    expect(await screen.findByText("pre-migration")).toBeInTheDocument();
  });

  it("does not rename to an empty name and reports rename failures", async () => {
    failures.set("rename_db_backup", "name already exists");
    renderSection();
    await screen.findByText("before-upgrade");
    fireEvent.click(
      screen.getAllByRole("button", {
        name: "settings.backupManager.rename",
      })[1],
    );
    const input = screen.getByPlaceholderText(
      "settings.backupManager.namePlaceholder",
    );
    fireEvent.change(input, { target: { value: "   " } });
    expect(
      screen.getByRole("button", { name: "a11y.confirmRename" }),
    ).toBeDisabled();

    fireEvent.change(input, { target: { value: "taken" } });
    fireEvent.click(screen.getByRole("button", { name: "a11y.confirmRename" }));
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("name already exists"),
    );
    // Still editing after a failure.
    fireEvent.click(screen.getByRole("button", { name: "a11y.cancelRename" }));
    expect(screen.getByText("before-upgrade")).toBeInTheDocument();
  });

  it("deletes a backup after confirmation", async () => {
    renderSection();
    await screen.findByText("before-upgrade");
    fireEvent.click(
      screen.getAllByRole("button", {
        name: "settings.backupManager.delete",
      })[1],
    );
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(
      within(dialog).getByRole("button", {
        name: "settings.backupManager.delete",
      }),
    );
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "settings.backupManager.deleteSuccess",
      ),
    );
    await waitFor(() =>
      expect(screen.queryByText("before-upgrade")).not.toBeInTheDocument(),
    );
  });

  it("keeps the backup when delete fails or is cancelled", async () => {
    failures.set("delete_db_backup", "file locked");
    renderSection();
    await screen.findByText("before-upgrade");
    fireEvent.click(
      screen.getAllByRole("button", {
        name: "settings.backupManager.delete",
      })[1],
    );
    let dialog = await screen.findByRole("dialog");
    fireEvent.click(
      within(dialog).getByRole("button", {
        name: "settings.backupManager.delete",
      }),
    );
    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith("file locked"),
    );
    dialog = screen.getByRole("dialog");
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.cancel" }),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(screen.getByText("before-upgrade")).toBeInTheDocument();
  });

  it("changes the backup interval and retention", async () => {
    const onSettingsChange = renderSection({
      backupIntervalHours: 24,
      backupRetainCount: 10,
    });
    const [interval, retain] = screen.getAllByRole("combobox");

    await userEvent.click(interval);
    await userEvent.click(
      await screen.findByRole("option", {
        name: "settings.backupManager.intervalDisabled",
      }),
    );
    expect(onSettingsChange).toHaveBeenCalledWith({ backupIntervalHours: 0 });

    await userEvent.click(retain);
    await userEvent.click(await screen.findByRole("option", { name: "30" }));
    expect(onSettingsChange).toHaveBeenCalledWith({ backupRetainCount: 30 });
  });
});
