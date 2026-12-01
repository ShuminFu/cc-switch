import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { StorageSection } from "@/components/settings/StorageSection";

const toastSuccessMock = vi.fn();
const toastInfoMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    info: (...args: unknown[]) => toastInfoMock(...args),
    error: vi.fn(),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && "count" in opts ? `${key}:${String(opts.count)}` : key,
  }),
}));

const { settingsApiMock } = vi.hoisted(() => ({
  settingsApiMock: {
    getStorageStats: vi.fn(),
    compactDatabase: vi.fn(),
    runStorageMaintenance: vi.fn(),
  },
}));

vi.mock("@/lib/api/settings", () => ({ settingsApi: settingsApiMock }));

const baseStats = {
  dbBytes: 2 * 1024 * 1024,
  walBytes: 1024,
  backupsBytes: 5 * 1024 * 1024,
  requestLogRows: 1200,
  streamCheckRows: 30,
  rollupRows: 77,
  oldestRequestLogAt: 1_700_000_000,
  backupCount: 4,
};

function renderSection() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <StorageSection onSettingsChange={vi.fn()} />
    </QueryClientProvider>,
  );
}

describe("StorageSection (DB-F2)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    settingsApiMock.getStorageStats.mockResolvedValue(baseStats);
  });

  it("shows sizes, row counts and the backup count", async () => {
    renderSection();
    expect(await screen.findByText("2.0 MB")).toBeInTheDocument();
    expect(screen.getByText("1.0 KB")).toBeInTheDocument();
    expect(screen.getByText("5.0 MB (4)")).toBeInTheDocument();
    expect(screen.getByText("77")).toBeInTheDocument();
    expect(screen.getByText("settings.storage.rollups")).toBeInTheDocument();
  });

  it("runs maintenance on demand and refreshes the stats", async () => {
    settingsApiMock.runStorageMaintenance.mockResolvedValue({
      reclaimedRows: 12,
      stats: { ...baseStats, requestLogRows: 0, oldestRequestLogAt: null },
    });
    renderSection();
    await screen.findByText("2.0 MB");
    fireEvent.click(screen.getByText("settings.storage.runNow"));
    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.storage.runNowSuccess:12",
        expect.anything(),
      ),
    );
    expect(
      await screen.findByText("settings.storage.none"),
    ).toBeInTheDocument();
  });

  it("reports when there was nothing to clean", async () => {
    settingsApiMock.runStorageMaintenance.mockResolvedValue({
      reclaimedRows: 0,
      stats: baseStats,
    });
    renderSection();
    await screen.findByText("2.0 MB");
    fireEvent.click(screen.getByText("settings.storage.runNow"));
    await waitFor(() =>
      expect(toastInfoMock).toHaveBeenCalledWith(
        "settings.storage.runNowNothing",
      ),
    );
  });
});
