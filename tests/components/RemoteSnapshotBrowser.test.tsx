import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { RemoteSnapshotBrowser } from "@/components/settings/sync/RemoteSnapshotBrowser";

const toastSuccessMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: vi.fn(),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: any) => (open ? <div>{children}</div> : null),
  DialogContent: ({ children }: any) => <div>{children}</div>,
  DialogDescription: ({ children }: any) => <div>{children}</div>,
  DialogFooter: ({ children }: any) => <div>{children}</div>,
  DialogHeader: ({ children }: any) => <div>{children}</div>,
  DialogTitle: ({ children }: any) => <h2>{children}</h2>,
}));

const { settingsMock, backupsMock } = vi.hoisted(() => ({
  settingsMock: {
    syncListRemoteSnapshots: vi.fn(),
    syncRestoreRemoteSnapshot: vi.fn(),
  },
  backupsMock: { getContentSummary: vi.fn() },
}));

vi.mock("@/lib/api/settings", () => ({
  settingsApi: settingsMock,
  backupsApi: backupsMock,
}));

const summary = {
  providers: 3,
  mcpServers: 1,
  prompts: 0,
  skills: 0,
  profiles: 0,
};

function renderBrowser(transport: "webdav" | "s3" | null = "webdav") {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <RemoteSnapshotBrowser transport={transport} />
    </QueryClientProvider>,
  );
}

describe("RemoteSnapshotBrowser (SYNC-F3)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    backupsMock.getContentSummary.mockResolvedValue(summary);
    settingsMock.syncListRemoteSnapshots.mockResolvedValue([
      {
        manifestPath: null,
        snapshotId: "s3",
        deviceName: "Laptop",
        createdAt: "2026-11-30T10:00:00Z",
        schemaVersion: 19,
        appVersion: null,
        summary,
        encrypted: false,
        compatible: true,
      },
      {
        manifestPath: "manifest-00aa.json",
        snapshotId: "s2",
        deviceName: "Desktop",
        createdAt: "2026-11-29T10:00:00Z",
        schemaVersion: 19,
        appVersion: null,
        summary: { ...summary, providers: 1 },
        encrypted: false,
        compatible: true,
      },
    ]);
  });

  it("renders nothing when sync is off", () => {
    const { container } = renderBrowser(null);
    expect(container).toBeEmptyDOMElement();
  });

  it("lists snapshots and restores an earlier one", async () => {
    settingsMock.syncRestoreRemoteSnapshot.mockResolvedValue("safety_1");
    renderBrowser("s3");
    fireEvent.click(screen.getByText("remoteSnapshots.open"));
    expect(await screen.findByText(/Desktop/)).toBeInTheDocument();
    expect(settingsMock.syncListRemoteSnapshots).toHaveBeenCalledWith("s3");
    // only the archived snapshot offers Restore
    const restoreButtons = screen.getAllByText("remoteSnapshots.restore");
    expect(restoreButtons).toHaveLength(1);
    fireEvent.click(restoreButtons[0]);
    expect(await screen.findByText("-2")).toBeInTheDocument();
    fireEvent.click(screen.getByText("remoteSnapshots.confirmRestore"));
    await waitFor(() =>
      expect(settingsMock.syncRestoreRemoteSnapshot).toHaveBeenCalledWith(
        "s3",
        "manifest-00aa.json",
      ),
    );
    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "remoteSnapshots.restored",
        expect.anything(),
      ),
    );
  });
});
