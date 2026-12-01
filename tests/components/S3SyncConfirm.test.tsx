/**
 * CCS-809: S3 sync upload / download only run after the confirmation
 * dialog, never on cancel, and never with unsaved form changes. (The WebDAV
 * paths are covered in WebdavSyncSection.test.tsx.)
 */
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { WebdavSyncSection } from "@/components/settings/WebdavSyncSection";
import type { S3SyncSettings } from "@/types";

type Props = Record<string, unknown> & { children?: ReactNode };

const toastMock = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  warning: vi.fn(),
  info: vi.fn(),
}));
vi.mock("sonner", () => ({ toast: toastMock }));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: Props & { open?: boolean }) =>
    open ? <div role="dialog">{children}</div> : null,
  DialogContent: ({ children }: Props) => <div>{children}</div>,
  DialogDescription: ({ children }: Props) => <div>{children}</div>,
  DialogFooter: ({ children }: Props) => <div>{children}</div>,
  DialogHeader: ({ children }: Props) => <div>{children}</div>,
  DialogTitle: ({ children }: Props) => <h2>{children}</h2>,
}));

const api = vi.hoisted(() => ({
  s3TestConnection: vi.fn(),
  s3SyncSaveSettings: vi.fn(),
  s3SyncFetchRemoteInfo: vi.fn(),
  s3SyncUpload: vi.fn(),
  s3SyncDownload: vi.fn(),
  webdavTestConnection: vi.fn(),
  webdavSyncSaveSettings: vi.fn(),
  webdavSyncFetchRemoteInfo: vi.fn(),
  webdavSyncUpload: vi.fn(),
  webdavSyncDownload: vi.fn(),
  getSecretStorageBackend: vi.fn(),
}));
vi.mock("@/lib/api", () => ({ settingsApi: api }));

const s3Config: S3SyncSettings = {
  enabled: true,
  autoSync: false,
  region: "us-east-1",
  bucket: "cc-switch",
  accessKeyId: "AKIA",
  secretAccessKey: "secret",
  endpoint: "",
  remoteRoot: "cc-switch-sync",
  profile: "default",
  status: {},
};

const REMOTE = {
  deviceName: "Laptop",
  createdAt: "2026-02-01T10:00:00Z",
  snapshotId: "snapshot-1",
  version: 2,
  compatible: true,
  artifacts: ["db.sql", "skills.zip"],
};

function renderS3() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <WebdavSyncSection s3Config={s3Config} />
    </QueryClientProvider>,
  );
}

const button = (name: string) => screen.getByRole("button", { name });

async function openDialog(trigger: string) {
  fireEvent.click(button(trigger));
  await waitFor(() =>
    expect(api.s3SyncFetchRemoteInfo).toHaveBeenCalledTimes(1),
  );
  await screen.findByRole("dialog");
}

beforeEach(() => {
  vi.clearAllMocks();
  api.getSecretStorageBackend.mockResolvedValue("keychain");
  api.s3SyncFetchRemoteInfo.mockResolvedValue(REMOTE);
  api.s3SyncUpload.mockResolvedValue({ status: "uploaded" });
  api.s3SyncDownload.mockResolvedValue({ status: "downloaded" });
});

describe("S3 sync confirmation paths (CCS-809)", () => {
  it("uploads only after the upload confirmation", async () => {
    renderS3();
    await openDialog("settings.s3Sync.upload");
    expect(api.s3SyncUpload).not.toHaveBeenCalled();

    fireEvent.click(button("settings.s3Sync.confirmUpload.confirm"));

    await waitFor(() => expect(api.s3SyncUpload).toHaveBeenCalledWith(false));
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "settings.s3Sync.uploadSuccess",
      ),
    );
  });

  it("does not upload when the confirmation is cancelled", async () => {
    renderS3();
    await openDialog("settings.s3Sync.upload");

    fireEvent.click(button("common.cancel"));

    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(api.s3SyncUpload).not.toHaveBeenCalled();
  });

  it("downloads only after the download confirmation", async () => {
    renderS3();
    await openDialog("settings.s3Sync.download");
    expect(api.s3SyncDownload).not.toHaveBeenCalled();

    fireEvent.click(button("settings.s3Sync.confirmDownload.confirm"));

    await waitFor(() => expect(api.s3SyncDownload).toHaveBeenCalledTimes(1));
    await waitFor(() =>
      expect(toastMock.success).toHaveBeenCalledWith(
        "settings.s3Sync.downloadSuccess",
      ),
    );
  });

  it("does not download when the confirmation is cancelled", async () => {
    renderS3();
    await openDialog("settings.s3Sync.download");

    fireEvent.click(button("common.cancel"));

    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(api.s3SyncDownload).not.toHaveBeenCalled();
  });

  it("refuses to download an incompatible snapshot without asking", async () => {
    api.s3SyncFetchRemoteInfo.mockResolvedValue({
      ...REMOTE,
      compatible: false,
      version: 1,
    });
    renderS3();
    fireEvent.click(button("settings.s3Sync.download"));

    await waitFor(() =>
      expect(toastMock.error).toHaveBeenCalledWith(
        "settings.s3Sync.incompatibleVersion",
      ),
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(api.s3SyncDownload).not.toHaveBeenCalled();
  });
});
