import type { ReactNode } from "react";
import { renderHook, act, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi, beforeEach } from "vitest";
import { useBackupManager } from "@/hooks/useBackupManager";

const calls: string[] = [];
const listDbBackupsMock = vi.fn();
const restoreDbBackupMock = vi.fn();
const updateTrayMenuMock = vi.fn();
const syncCurrentProvidersLiveMock = vi.fn();

vi.mock("@/lib/api", () => ({
  backupsApi: {
    listDbBackups: (...args: unknown[]) => listDbBackupsMock(...args),
    restoreDbBackup: (...args: unknown[]) => restoreDbBackupMock(...args),
  },
  providersApi: {
    updateTrayMenu: (...args: unknown[]) => updateTrayMenuMock(...args),
  },
  settingsApi: {
    syncCurrentProvidersLive: (...args: unknown[]) =>
      syncCurrentProvidersLiveMock(...args),
  },
}));

function createWrapper() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return { wrapper, queryClient };
}

describe("useBackupManager restore", () => {
  beforeEach(() => {
    calls.length = 0;
    listDbBackupsMock.mockReset().mockResolvedValue([]);
    restoreDbBackupMock.mockReset().mockImplementation(async () => {
      // The backend runs the live re-sync before the command resolves.
      calls.push("restore+backend-sync");
      return { success: true, safetyBackupId: "db_backup_1" };
    });
    updateTrayMenuMock.mockReset().mockImplementation(async () => {
      calls.push("tray");
      return true;
    });
    syncCurrentProvidersLiveMock.mockReset();
  });

  it("syncs once (backend), rebuilds the tray once and refetches afterwards", async () => {
    const { wrapper, queryClient } = createWrapper();
    const invalidateSpy = vi
      .spyOn(queryClient, "invalidateQueries")
      .mockImplementation(async () => {
        calls.push("invalidate");
      });

    const { result } = renderHook(() => useBackupManager(), { wrapper });
    await waitFor(() => expect(listDbBackupsMock).toHaveBeenCalled());

    let restored: unknown;
    await act(async () => {
      restored = await result.current.restore("db_backup_old.db");
    });

    expect(restored).toEqual({ success: true, safetyBackupId: "db_backup_1" });
    expect(restoreDbBackupMock).toHaveBeenCalledTimes(1);
    expect(restoreDbBackupMock).toHaveBeenCalledWith("db_backup_old.db");
    expect(syncCurrentProvidersLiveMock).not.toHaveBeenCalled();
    expect(updateTrayMenuMock).toHaveBeenCalledTimes(1);
    expect(invalidateSpy).toHaveBeenCalled();
    // providers/settings refetch (invalidate) happens after sync and tray rebuild
    expect(calls.slice(0, 3)).toEqual([
      "restore+backend-sync",
      "tray",
      "invalidate",
    ]);
  });

  it("still resolves with the warning when the live sync failed", async () => {
    restoreDbBackupMock.mockResolvedValue({
      success: true,
      safetyBackupId: "db_backup_2",
      warning: "Post-operation synchronization failed: boom",
    });
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useBackupManager(), { wrapper });

    let restored: { warning?: string } | undefined;
    await act(async () => {
      restored = await result.current.restore("db_backup_old.db");
    });

    expect(restored?.warning).toContain("boom");
    expect(updateTrayMenuMock).toHaveBeenCalledTimes(1);
  });

  it("does not fail the restore when the tray rebuild fails", async () => {
    updateTrayMenuMock.mockRejectedValue(new Error("tray down"));
    const consoleSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useBackupManager(), { wrapper });

    await act(async () => {
      await result.current.restore("db_backup_old.db");
    });
    expect(updateTrayMenuMock).toHaveBeenCalledTimes(1);
    consoleSpy.mockRestore();
  });
});
