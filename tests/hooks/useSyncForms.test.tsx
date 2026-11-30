import type { ReactNode } from "react";
import { renderHook, act } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useWebdavSyncForm } from "@/components/settings/webdavSync/useWebdavSyncForm";
import { useS3SyncForm } from "@/components/settings/webdavSync/useS3SyncForm";
import type { S3SyncSettings, WebDavSyncSettings } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";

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
const toastMock = vi.hoisted(() => ({
  error: vi.fn(),
  success: vi.fn(),
  warning: vi.fn(),
  info: vi.fn(),
}));

vi.mock("@/lib/api", () => ({ settingsApi: api }));
vi.mock("sonner", () => ({ toast: toastMock }));

const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={createTestQueryClient()}>
    {children}
  </QueryClientProvider>
);

const webdavConfig: WebDavSyncSettings = {
  enabled: true,
  baseUrl: "https://dav.jianguoyun.com/dav/",
  username: "me",
  password: "secret",
  remoteRoot: "root",
  profile: "work",
  autoSync: false,
};

describe("useWebdavSyncForm", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
  });

  it("loads the form and detects the preset from the config", () => {
    const { result } = renderHook(
      () => useWebdavSyncForm({ config: webdavConfig }),
      { wrapper },
    );
    expect(result.current.form.baseUrl).toBe(webdavConfig.baseUrl);
    expect(result.current.presetId).toBe("jianguoyun");
    expect(result.current.dirty).toBe(false);
    expect(result.current.hasSavedConfig).toBe(true);
    expect(result.current.currentRemotePath).toBe("/root/v2/db-v6/work");
  });

  it("marks the form dirty and only sends a password once touched", () => {
    const { result } = renderHook(
      () => useWebdavSyncForm({ config: webdavConfig }),
      { wrapper },
    );
    act(() => result.current.updateField("username", "other"));
    expect(result.current.dirty).toBe(true);
    expect(result.current.buildSettings()?.password).toBe("");

    act(() => result.current.updateField("password", "new-pass"));
    expect(result.current.buildSettings()?.password).toBe("new-pass");
  });

  it("refuses to test without a server URL", async () => {
    const { result } = renderHook(() => useWebdavSyncForm({}), { wrapper });
    await act(async () => {
      await result.current.handleTest();
    });
    expect(api.webdavTestConnection).not.toHaveBeenCalled();
    expect(toastMock.error).toHaveBeenCalledWith(
      "settings.webdavSync.missingUrl",
    );
  });

  it("tests the connection with the saved password when untouched", async () => {
    api.webdavTestConnection.mockResolvedValue(undefined);
    const { result } = renderHook(
      () => useWebdavSyncForm({ config: webdavConfig }),
      { wrapper },
    );
    await act(async () => {
      await result.current.handleTest();
    });
    expect(api.webdavTestConnection).toHaveBeenCalledWith(
      expect.objectContaining({ baseUrl: webdavConfig.baseUrl, password: "" }),
      true,
    );
    expect(result.current.actionState).toBe("idle");
  });

  it("asks for confirmation before enabling auto sync", () => {
    const { result } = renderHook(
      () =>
        useWebdavSyncForm({
          config: webdavConfig,
          settings: { autoSyncConfirmed: false } as never,
        }),
      { wrapper },
    );
    act(() => result.current.handleAutoSyncChange(true));
    expect(result.current.showAutoSyncConfirm).toBe(true);
    expect(result.current.form.autoSync).toBe(false);
  });
});

const s3Config: S3SyncSettings = {
  enabled: true,
  autoSync: false,
  region: "us-east-1",
  bucket: "my-bucket",
  accessKeyId: "AKIA",
  secretAccessKey: "",
  remoteRoot: "cc-switch-sync",
  profile: "default",
};

describe("useS3SyncForm", () => {
  beforeEach(() => {
    Object.values(api).forEach((fn) => fn.mockReset());
  });

  it("builds trimmed settings from the loaded config", () => {
    const { result } = renderHook(() => useS3SyncForm(s3Config), { wrapper });
    expect(result.current.buildS3Settings()).toMatchObject({
      bucket: "my-bucket",
      region: "us-east-1",
      endpoint: undefined,
    });
    expect(result.current.hasS3SavedConfig).toBe(true);
    expect(result.current.currentS3RemotePath).toBe(
      "my-bucket/cc-switch-sync/v2/db-v6/default",
    );
  });

  it("refuses to test without a bucket", async () => {
    const { result } = renderHook(() => useS3SyncForm(undefined), { wrapper });
    await act(async () => {
      await result.current.handleS3Test();
    });
    expect(api.s3TestConnection).not.toHaveBeenCalled();
    expect(toastMock.error).toHaveBeenCalledWith(
      "settings.s3Sync.missingBucket",
    );
  });

  it("saves, clears the dirty flag and re-tests the connection", async () => {
    api.s3SyncSaveSettings.mockResolvedValue(undefined);
    api.s3TestConnection.mockResolvedValue(undefined);
    const { result } = renderHook(() => useS3SyncForm(s3Config), { wrapper });
    act(() => {
      result.current.setS3Region("eu-west-1");
      result.current.markS3Dirty();
    });
    expect(result.current.s3Dirty).toBe(true);

    await act(async () => {
      await result.current.handleS3Save();
    });
    expect(api.s3SyncSaveSettings).toHaveBeenCalledWith(
      expect.objectContaining({ region: "eu-west-1" }),
      false,
    );
    expect(api.s3TestConnection).toHaveBeenCalledWith(
      expect.objectContaining({ region: "eu-west-1" }),
      true,
    );
    expect(result.current.s3Dirty).toBe(false);
    expect(result.current.s3JustSaved).toBe(true);
  });

  it("blocks uploads while there are unsaved changes", async () => {
    const { result } = renderHook(() => useS3SyncForm(s3Config), { wrapper });
    act(() => result.current.markS3Dirty());
    await act(async () => {
      await result.current.handleS3UploadClick();
    });
    expect(api.s3SyncFetchRemoteInfo).not.toHaveBeenCalled();
    expect(toastMock.error).toHaveBeenCalledWith(
      "settings.s3Sync.unsavedChanges",
    );
  });
});
