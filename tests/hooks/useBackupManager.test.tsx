import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";

const api = vi.hoisted(() => ({
  listDbBackups: vi.fn(),
  createDbBackup: vi.fn(),
  restoreDbBackup: vi.fn(),
  renameDbBackup: vi.fn(),
  deleteDbBackup: vi.fn(),
}));
vi.mock("@/lib/api", () => ({ backupsApi: api }));

import { useBackupManager } from "@/hooks/useBackupManager";

const entry = (filename: string) => ({
  filename,
  sizeBytes: 1,
  createdAt: "t",
});

describe("useBackupManager (INFRA-12)", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
    api.listDbBackups.mockResolvedValue([entry("a.db")]);
  });

  function setup() {
    const client = createTestQueryClient();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    return { client, ...renderHook(() => useBackupManager(), { wrapper }) };
  }

  it("lists backups and refetches after create / rename / delete", async () => {
    const { result } = setup();
    await waitFor(() =>
      expect(result.current.backups).toEqual([entry("a.db")]),
    );

    api.createDbBackup.mockResolvedValue("b.db");
    api.listDbBackups.mockResolvedValue([entry("a.db"), entry("b.db")]);
    await act(() => result.current.create());
    await waitFor(() => expect(result.current.backups).toHaveLength(2));

    api.renameDbBackup.mockResolvedValue("c.db");
    await act(() =>
      result.current.rename({ oldFilename: "b.db", newName: "c" }),
    );
    expect(api.renameDbBackup).toHaveBeenCalledWith("b.db", "c");

    api.deleteDbBackup.mockResolvedValue(undefined);
    api.listDbBackups.mockResolvedValue([]);
    await act(() => result.current.remove("a.db"));
    await waitFor(() => expect(result.current.backups).toEqual([]));
    expect(api.listDbBackups.mock.calls.length).toBeGreaterThanOrEqual(4);
  });

  it("restore invalidates every query so the UI reloads restored data", async () => {
    const { result, client } = setup();
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    const invalidate = vi.spyOn(client, "invalidateQueries");
    api.restoreDbBackup.mockResolvedValue("safety.db");

    await act(() => result.current.restore("a.db"));
    expect(api.restoreDbBackup).toHaveBeenCalledWith("a.db");
    expect(invalidate).toHaveBeenCalledWith();
  });

  it("surfaces mutation failures to the caller", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.isLoading).toBe(false));
    api.createDbBackup.mockRejectedValue(new Error("disk full"));
    await expect(result.current.create()).rejects.toThrow("disk full");
  });
});
