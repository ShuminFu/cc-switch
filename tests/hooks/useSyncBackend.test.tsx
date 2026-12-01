/**
 * CCS-609: WebDAV and S3 run the same sync flow, so they pass the same
 * suite (test, save + auto-test, confirm-gated upload/download, conflict
 * and re-initialise hand-off).
 */
import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  useSyncBackend,
  type SyncKind,
  type SyncSettings,
} from "@/hooks/useSyncBackend";
import { createTestQueryClient } from "../utils/testQueryClient";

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

const api = vi.hoisted(() => ({
  webdavTestConnection: vi.fn(),
  webdavSyncSaveSettings: vi.fn(),
  webdavSyncFetchRemoteInfo: vi.fn(),
  webdavSyncUpload: vi.fn(),
  webdavSyncDownload: vi.fn(),
  s3TestConnection: vi.fn(),
  s3SyncSaveSettings: vi.fn(),
  s3SyncFetchRemoteInfo: vi.fn(),
  s3SyncUpload: vi.fn(),
  s3SyncDownload: vi.fn(),
}));
vi.mock("@/lib/api", () => ({ settingsApi: api }));

const REMOTE = {
  deviceName: "Laptop",
  createdAt: "2026-02-01T10:00:00Z",
  snapshotId: "snapshot-1",
  version: 2,
  protocolVersion: 2,
  dbCompatVersion: 6,
  compatible: true,
  artifacts: ["db.sql", "skills.zip"],
  layout: "current",
  remotePath: "/cc-switch-sync/v2/db-v6/default",
};

interface Case<K extends SyncKind> {
  kind: K;
  ns: string;
  config: SyncSettings<K>;
  /** Config with the required field missing. */
  incomplete: SyncSettings<K>;
  missingKey: string;
  /** A field edit that marks the form dirty. */
  edit: (hook: ReturnType<typeof useSyncBackend<K>>) => void;
  api: {
    test: ReturnType<typeof vi.fn>;
    save: ReturnType<typeof vi.fn>;
    fetchRemoteInfo: ReturnType<typeof vi.fn>;
    upload: ReturnType<typeof vi.fn>;
    download: ReturnType<typeof vi.fn>;
  };
}

const webdavCase: Case<"webdav"> = {
  kind: "webdav",
  ns: "settings.webdavSync",
  config: {
    enabled: true,
    baseUrl: "https://dav.example.com/dav/",
    username: "alice",
    password: "secret",
    remoteRoot: "cc-switch-sync",
    profile: "default",
    autoSync: false,
    status: {},
  },
  incomplete: { enabled: true, baseUrl: "", username: "alice" },
  missingKey: "settings.webdavSync.missingUrl",
  edit: (hook) => hook.updateField("username", "bob"),
  api: {
    test: api.webdavTestConnection,
    save: api.webdavSyncSaveSettings,
    fetchRemoteInfo: api.webdavSyncFetchRemoteInfo,
    upload: api.webdavSyncUpload,
    download: api.webdavSyncDownload,
  },
};

const s3Case: Case<"s3"> = {
  kind: "s3",
  ns: "settings.s3Sync",
  config: {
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
  },
  incomplete: { enabled: true, bucket: "", accessKeyId: "AKIA" },
  missingKey: "settings.s3Sync.missingBucket",
  edit: (hook) => hook.updateField("region", "eu-west-1"),
  api: {
    test: api.s3TestConnection,
    save: api.s3SyncSaveSettings,
    fetchRemoteInfo: api.s3SyncFetchRemoteInfo,
    upload: api.s3SyncUpload,
    download: api.s3SyncDownload,
  },
};

const CASES = [webdavCase, s3Case] as Case<SyncKind>[];

function wrapper({ children }: { children: ReactNode }) {
  return (
    <QueryClientProvider client={createTestQueryClient()}>
      {children}
    </QueryClientProvider>
  );
}

describe.each(CASES)("useSyncBackend($kind)", (c) => {
  const onConflict = vi.fn();
  const onReinit = vi.fn();

  function setup(config: SyncSettings<SyncKind> = c.config) {
    return renderHook(
      () => useSyncBackend(c.kind, { config, onConflict, onReinit }),
      { wrapper },
    );
  }

  beforeEach(() => {
    vi.clearAllMocks();
    c.api.test.mockResolvedValue({ success: true });
    c.api.save.mockResolvedValue({ success: true });
    c.api.fetchRemoteInfo.mockResolvedValue(REMOTE);
    c.api.upload.mockResolvedValue({ status: "uploaded" });
    c.api.download.mockResolvedValue({ status: "downloaded" });
  });

  it("knows whether a config was saved", () => {
    expect(setup().result.current.hasSavedConfig).toBe(true);
    expect(setup(c.incomplete).result.current.hasSavedConfig).toBe(false);
  });

  it("refuses to test or save without the required field", async () => {
    const { result } = setup(c.incomplete);
    await act(() => result.current.test());
    await act(() => result.current.save());
    expect(toastMock.error).toHaveBeenCalledWith(c.missingKey);
    expect(c.api.test).not.toHaveBeenCalled();
    expect(c.api.save).not.toHaveBeenCalled();
  });

  it("tests the connection, keeping the stored secret", async () => {
    const { result } = setup();
    await act(() => result.current.test());
    expect(c.api.test).toHaveBeenCalledWith(expect.any(Object), true);
    expect(toastMock.success).toHaveBeenCalledWith(`${c.ns}.testSuccess`);
  });

  it("saving invalidates only the settings and does not delay the test (CCS-1037)", async () => {
    const client = createTestQueryClient();
    const invalidate = vi.spyOn(client, "invalidateQueries");
    // Never settles: the connection test must not wait for it.
    invalidate.mockReturnValue(new Promise(() => {}));
    const { result } = renderHook(
      () => useSyncBackend(c.kind, { config: c.config, onConflict, onReinit }),
      {
        wrapper: ({ children }) => (
          <QueryClientProvider client={client}>{children}</QueryClientProvider>
        ),
      },
    );
    await act(() => result.current.save());
    expect(invalidate.mock.calls).toEqual([[{ queryKey: ["settings"] }]]);
    expect(c.api.test).toHaveBeenCalled();
  });

  it("saves, clears the dirty flag and tests the saved settings", async () => {
    const { result } = setup();
    act(() => c.edit(result.current));
    expect(result.current.dirty).toBe(true);

    await act(() => result.current.save());

    expect(c.api.save).toHaveBeenCalledWith(expect.any(Object), false, false);
    expect(c.api.test).toHaveBeenLastCalledWith(expect.any(Object), true);
    expect(result.current.dirty).toBe(false);
    expect(result.current.justSaved).toBe(true);
    expect(toastMock.success).toHaveBeenCalledWith(
      `${c.ns}.saveAndTestSuccess`,
    );
  });

  it("warns when the post-save connection test fails", async () => {
    c.api.test.mockRejectedValueOnce(new Error("offline"));
    const { result } = setup();
    await act(() => result.current.save());
    expect(toastMock.warning).toHaveBeenCalledWith(`${c.ns}.saveAndTestFailed`);
  });

  it("marks the secret as touched only when it is edited", async () => {
    const { result } = setup();
    const secretField = c.kind === "webdav" ? "password" : "secretAccessKey";
    act(() =>
      (result.current.updateField as (f: string, v: string) => void)(
        secretField,
        "new-secret",
      ),
    );
    await act(() => result.current.save());
    expect(c.api.save).toHaveBeenCalledWith(
      expect.objectContaining({ [secretField]: "new-secret" }),
      true,
      false,
    );
  });

  it("blocks upload and download with unsaved changes", async () => {
    const { result } = setup();
    act(() => c.edit(result.current));
    await act(() => result.current.requestUpload());
    await act(() => result.current.requestDownload());
    expect(toastMock.error).toHaveBeenCalledWith(`${c.ns}.unsavedChanges`);
    expect(c.api.fetchRemoteInfo).not.toHaveBeenCalled();
  });

  it("uploads only after the confirmation", async () => {
    const { result } = setup();
    await act(() => result.current.requestUpload());
    expect(result.current.dialog).toBe("upload");
    expect(result.current.remoteInfo).toEqual(REMOTE);
    expect(c.api.upload).not.toHaveBeenCalled();

    await act(() => result.current.confirmUpload());

    expect(result.current.dialog).toBeNull();
    expect(c.api.upload).toHaveBeenCalledWith(false);
    expect(toastMock.success).toHaveBeenCalledWith(`${c.ns}.uploadSuccess`);
  });

  it("opens the upload confirmation for an empty remote", async () => {
    c.api.fetchRemoteInfo.mockResolvedValueOnce({ empty: true });
    const { result } = setup();
    await act(() => result.current.requestUpload());
    expect(result.current.dialog).toBe("upload");
    expect(result.current.remoteInfo).toBeNull();
  });

  it("downloads only after the confirmation", async () => {
    const { result } = setup();
    await act(() => result.current.requestDownload());
    expect(result.current.dialog).toBe("download");
    expect(c.api.download).not.toHaveBeenCalled();

    await act(() => result.current.confirmDownload());

    expect(c.api.download).toHaveBeenCalledTimes(1);
    expect(toastMock.success).toHaveBeenCalledWith(`${c.ns}.downloadSuccess`);
  });

  it("does not offer a download of an empty or incompatible remote", async () => {
    const { result } = setup();
    c.api.fetchRemoteInfo.mockResolvedValueOnce({ empty: true });
    await act(() => result.current.requestDownload());
    expect(toastMock.info).toHaveBeenCalledWith(`${c.ns}.noRemoteData`);

    c.api.fetchRemoteInfo.mockResolvedValueOnce({
      ...REMOTE,
      compatible: false,
    });
    await act(() => result.current.requestDownload());
    expect(toastMock.error).toHaveBeenCalledWith(`${c.ns}.incompatibleVersion`);
    expect(result.current.dialog).toBeNull();
    expect(c.api.download).not.toHaveBeenCalled();
  });

  it("hands a conflict to the caller instead of a toast", async () => {
    c.api.upload.mockRejectedValueOnce("[SYNC_CONFLICT] Remote changed");
    const { result } = setup();
    await act(() => result.current.runUpload(false));
    expect(onConflict).toHaveBeenCalledWith(c.kind, "Remote changed");
    expect(toastMock.error).not.toHaveBeenCalled();
  });

  it("hands a passphrase mismatch to the re-initialise flow", async () => {
    c.api.upload.mockRejectedValueOnce(
      "[sync.passphrase_mismatch] passphrase does not unlock the remote",
    );
    const { result } = setup();
    await act(() => result.current.runUpload(false));
    expect(onReinit).toHaveBeenCalledWith(c.kind, "sync.passphrase_mismatch");

    await act(() => result.current.runUpload(true, true));
    expect(c.api.upload).toHaveBeenLastCalledWith(true, true);
  });

  it("reports other upload and download failures", async () => {
    c.api.upload.mockRejectedValueOnce(new Error("network down"));
    c.api.download.mockRejectedValueOnce(new Error("network down"));
    const { result } = setup();
    await act(() => result.current.runUpload(false));
    await act(() => result.current.runDownload());
    expect(toastMock.error).toHaveBeenCalledWith(`${c.ns}.uploadFailed`);
    expect(toastMock.error).toHaveBeenCalledWith(`${c.ns}.downloadFailed`);
    expect(onConflict).not.toHaveBeenCalled();
  });

  it("follows the saved config while the form is clean", async () => {
    const { result, rerender } = renderHook(
      ({ config }) => useSyncBackend(c.kind, { config, onConflict, onReinit }),
      { wrapper, initialProps: { config: c.config } },
    );
    expect(result.current.form.profile).toBe("default");
    rerender({ config: { ...c.config, profile: "work" } });
    await waitFor(() => expect(result.current.form.profile).toBe("work"));
  });
});
