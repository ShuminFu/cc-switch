import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useBackupManager } from "@/hooks/useBackupManager";
import { createQueryWrapper } from "../utils/queryWrapper";

const backupsApiMock = vi.hoisted(() => ({
  listDbBackups: vi.fn(),
  createDbBackup: vi.fn(),
  restoreDbBackup: vi.fn(),
  renameDbBackup: vi.fn(),
  deleteDbBackup: vi.fn(),
}));

vi.mock("@/lib/api", () => ({ backupsApi: backupsApiMock }));

const backup = (filename: string) => ({
  filename,
  sizeBytes: 1024,
  createdAt: "2026-01-01T00:00:00Z",
});

describe("useBackupManager", () => {
  beforeEach(() => {
    Object.values(backupsApiMock).forEach((fn) => fn.mockReset());
    backupsApiMock.listDbBackups.mockResolvedValue([backup("a.db")]);
  });

  it("lists backups and refetches after create, rename and delete", async () => {
    backupsApiMock.createDbBackup.mockResolvedValue("b.db");
    backupsApiMock.renameDbBackup.mockResolvedValue("c.db");
    backupsApiMock.deleteDbBackup.mockResolvedValue(undefined);
    const { wrapper } = createQueryWrapper();
    const { result } = renderHook(() => useBackupManager(), { wrapper });

    await waitFor(() => expect(result.current.backups).toHaveLength(1));
    expect(result.current.isLoading).toBe(false);

    backupsApiMock.listDbBackups.mockResolvedValue([
      backup("a.db"),
      backup("b.db"),
    ]);
    await act(() => result.current.create());
    await waitFor(() => expect(result.current.backups).toHaveLength(2));

    await act(() =>
      result.current.rename({ oldFilename: "b.db", newName: "c" }),
    );
    expect(backupsApiMock.renameDbBackup).toHaveBeenCalledWith("b.db", "c");

    await act(() => result.current.remove("a.db"));
    expect(backupsApiMock.deleteDbBackup).toHaveBeenCalledWith("a.db");
    expect(backupsApiMock.listDbBackups).toHaveBeenCalledTimes(4);
  });

  it("invalidates every query after restoring a backup", async () => {
    backupsApiMock.restoreDbBackup.mockResolvedValue("safety.db");
    const { wrapper, queryClient } = createQueryWrapper();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    const { result } = renderHook(() => useBackupManager(), { wrapper });
    await waitFor(() => expect(result.current.backups).toHaveLength(1));

    await act(() => result.current.restore("a.db"));

    expect(backupsApiMock.restoreDbBackup).toHaveBeenCalledWith("a.db");
    expect(invalidate).toHaveBeenCalledWith();
  });
});
