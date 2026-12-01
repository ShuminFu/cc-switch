import {
  render,
  screen,
  fireEvent,
  waitFor,
  act,
} from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

import { SyncConflictHost } from "@/components/settings/sync/SyncConflictHost";
import { openSyncConflict, type SyncConflictInfo } from "@/lib/syncConflict";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && "id" in opts ? `${key}:${String(opts.id)}` : key,
  }),
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: any) => (open ? <div>{children}</div> : null),
  DialogContent: ({ children }: any) => <div>{children}</div>,
  DialogDescription: ({ children }: any) => <div>{children}</div>,
  DialogFooter: ({ children }: any) => <div>{children}</div>,
  DialogHeader: ({ children }: any) => <div>{children}</div>,
  DialogTitle: ({ children }: any) => <h2>{children}</h2>,
}));

const { apiMock } = vi.hoisted(() => ({
  apiMock: {
    syncCheckConflict: vi.fn(),
    webdavSyncUpload: vi.fn(),
    webdavSyncDownload: vi.fn(),
    s3SyncUpload: vi.fn(),
    s3SyncDownload: vi.fn(),
  },
}));

vi.mock("@/lib/api/settings", () => ({ settingsApi: apiMock }));

const summary = (providers: number) => ({
  providers,
  mcpServers: 2,
  prompts: 0,
  skills: 0,
  profiles: 0,
});

const info: SyncConflictInfo = {
  remoteChanged: true,
  localChanged: true,
  conflict: true,
  local: {
    deviceName: "Desktop",
    createdAt: null,
    schemaVersion: 19,
    appVersion: "3.18.0",
    summary: summary(4),
  },
  remote: {
    deviceName: "Laptop",
    createdAt: "2026-11-30T10:00:00Z",
    schemaVersion: 19,
    appVersion: "3.18.0",
    summary: summary(6),
  },
};

function renderHost() {
  const client = new QueryClient();
  return render(
    <QueryClientProvider client={client}>
      <SyncConflictHost />
    </QueryClientProvider>,
  );
}

describe("SyncConflictHost (SYNC-F1)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("shows both sides with count deltas when opened with info", () => {
    renderHost();
    act(() => openSyncConflict({ transport: "webdav", info }));
    expect(screen.getByText("Laptop")).toBeInTheDocument();
    expect(screen.getByText("Desktop")).toBeInTheDocument();
    expect(screen.getByText("+2")).toBeInTheDocument();
    expect(screen.getByText("syncConflict.bothChanged")).toBeInTheDocument();
  });

  it("fetches the info itself when opened from the auto-sync toast", async () => {
    apiMock.syncCheckConflict.mockResolvedValue(info);
    renderHost();
    act(() => openSyncConflict({ transport: "s3" }));
    await waitFor(() =>
      expect(apiMock.syncCheckConflict).toHaveBeenCalledWith("s3"),
    );
    expect(await screen.findByText("Laptop")).toBeInTheDocument();
  });

  it("take remote downloads and reports the safety backup", async () => {
    apiMock.webdavSyncDownload.mockResolvedValue({
      status: "downloaded",
      backupId: "safety_backup_1",
    });
    renderHost();
    act(() => openSyncConflict({ transport: "webdav", info }));
    fireEvent.click(screen.getByText("syncConflict.takeRemote"));
    await waitFor(() =>
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "syncConflict.tookRemote",
        expect.objectContaining({
          description: "syncConflict.backupCreated:safety_backup_1",
        }),
      ),
    );
    expect(screen.queryByText("Laptop")).not.toBeInTheDocument();
  });

  it("keep local force-uploads to the chosen transport", async () => {
    apiMock.s3SyncUpload.mockResolvedValue({ status: "uploaded" });
    renderHost();
    act(() => openSyncConflict({ transport: "s3", info }));
    fireEvent.click(screen.getByText("syncConflict.keepLocal"));
    await waitFor(() => expect(apiMock.s3SyncUpload).toHaveBeenCalled());
    expect(apiMock.webdavSyncUpload).not.toHaveBeenCalled();
  });

  it("cancel closes without syncing", () => {
    renderHost();
    act(() => openSyncConflict({ transport: "webdav", info }));
    fireEvent.click(screen.getByText("common.cancel"));
    expect(screen.queryByText("Laptop")).not.toBeInTheDocument();
    expect(apiMock.webdavSyncUpload).not.toHaveBeenCalled();
    expect(apiMock.webdavSyncDownload).not.toHaveBeenCalled();
  });
});
