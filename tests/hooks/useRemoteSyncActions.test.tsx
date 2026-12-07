import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import en from "@/i18n/locales/en.json";
import {
  useRemoteSyncActions,
  type RemoteSyncApi,
  type RemoteSyncI18nPrefix,
} from "@/hooks/useRemoteSyncActions";
import type { RemoteSnapshotInfo } from "@/types";

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();
const toastInfoMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
    info: (...args: unknown[]) => toastInfoMock(...args),
  },
}));

// Resolve keys against the real English locale so the assertions check the
// text users see, including interpolated values.
function translate(key: string, options?: Record<string, unknown>): string {
  const value = key
    .split(".")
    .reduce<unknown>(
      (node, part) =>
        node && typeof node === "object"
          ? (node as Record<string, unknown>)[part]
          : undefined,
      en,
    );
  if (typeof value !== "string") return key;
  return value.replace(/\{\{\s*(\w+)\s*\}\}/g, (_, name: string) =>
    String(options?.[name] ?? `{{${name}}}`),
  );
}

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: translate }),
}));

const enMessages = en.settings as unknown as Record<
  string,
  Record<string, string>
>;

const transports: Array<{
  name: string;
  prefix: RemoteSyncI18nPrefix;
  section: string;
}> = [
  { name: "webdav", prefix: "settings.webdavSync", section: "webdavSync" },
  { name: "s3", prefix: "settings.s3Sync", section: "s3Sync" },
];

const remoteSnapshot: RemoteSnapshotInfo = {
  deviceName: "My MacBook",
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

function createApi() {
  return {
    fetchRemoteInfo: vi.fn<RemoteSyncApi["fetchRemoteInfo"]>(),
    upload: vi.fn<RemoteSyncApi["upload"]>(),
    download: vi.fn<RemoteSyncApi["download"]>(),
  };
}

function setup(prefix: RemoteSyncI18nPrefix, initialDirty = false) {
  const api = createApi();
  api.fetchRemoteInfo.mockResolvedValue(remoteSnapshot);
  api.upload.mockResolvedValue({ status: "uploaded" });
  api.download.mockResolvedValue({ status: "downloaded" });

  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const invalidateSpy = vi
    .spyOn(client, "invalidateQueries")
    .mockResolvedValue(undefined);
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );

  const view = renderHook(
    ({ dirty }: { dirty: boolean }) =>
      useRemoteSyncActions({ api, i18nPrefix: prefix, dirty }),
    { initialProps: { dirty: initialDirty }, wrapper },
  );
  return { api, invalidateSpy, ...view };
}

describe.each(transports)(
  "useRemoteSyncActions ($name)",
  ({ prefix, section }) => {
    const text = (key: string) => enMessages[section][key];

    beforeEach(() => {
      toastSuccessMock.mockReset();
      toastErrorMock.mockReset();
      toastInfoMock.mockReset();
    });

    it("blocks upload and download while the form has unsaved changes", async () => {
      const { result, api } = setup(prefix, true);

      await act(() => result.current.onUploadClick());
      await act(() => result.current.onDownloadClick());

      expect(toastErrorMock).toHaveBeenCalledTimes(2);
      expect(toastErrorMock).toHaveBeenCalledWith(text("unsavedChanges"));
      expect(api.fetchRemoteInfo).not.toHaveBeenCalled();
      expect(result.current.dialogType).toBeNull();
    });

    it("blocks the upload confirm when the form becomes dirty after the dialog opens", async () => {
      const { result, rerender, api } = setup(prefix);

      await act(() => result.current.onUploadClick());
      expect(result.current.dialogType).toBe("upload");

      rerender({ dirty: true });
      await act(() => result.current.onUploadConfirm());

      expect(toastErrorMock).toHaveBeenCalledWith(text("unsavedChanges"));
      expect(api.upload).not.toHaveBeenCalled();
    });

    it("blocks the download confirm when the form becomes dirty after the dialog opens", async () => {
      const { result, rerender, api } = setup(prefix);

      await act(() => result.current.onDownloadClick());
      expect(result.current.dialogType).toBe("download");

      rerender({ dirty: true });
      await act(() => result.current.onDownloadConfirm());

      expect(toastErrorMock).toHaveBeenCalledWith(text("unsavedChanges"));
      expect(api.download).not.toHaveBeenCalled();
    });

    it("opens the upload dialog without remote info when the remote is empty", async () => {
      const { result, api } = setup(prefix);
      api.fetchRemoteInfo.mockResolvedValueOnce({ empty: true });

      await act(() => result.current.onUploadClick());

      expect(result.current.dialogType).toBe("upload");
      expect(result.current.remoteInfo).toBeNull();
      expect(result.current.actionState).toBe("idle");
      expect(toastInfoMock).not.toHaveBeenCalled();
    });

    it("shows the remote snapshot in the upload dialog", async () => {
      const { result } = setup(prefix);

      await act(() => result.current.onUploadClick());

      expect(result.current.dialogType).toBe("upload");
      expect(result.current.remoteInfo).toEqual(remoteSnapshot);
    });

    it("reports a failed remote fetch on upload", async () => {
      const { result, api } = setup(prefix);
      api.fetchRemoteInfo.mockRejectedValueOnce(new Error("offline"));

      await act(() => result.current.onUploadClick());

      expect(toastErrorMock).toHaveBeenCalledWith(text("fetchRemoteFailed"));
      expect(result.current.dialogType).toBeNull();
      expect(result.current.actionState).toBe("idle");
    });

    it("tells the user there is nothing to download when the remote is empty", async () => {
      const { result, api } = setup(prefix);
      api.fetchRemoteInfo.mockResolvedValueOnce({ empty: true });

      await act(() => result.current.onDownloadClick());

      expect(toastInfoMock).toHaveBeenCalledWith(text("noRemoteData"));
      expect(result.current.dialogType).toBeNull();
      expect(api.download).not.toHaveBeenCalled();
    });

    it("blocks an incompatible remote and names the protocol and database versions", async () => {
      const { result, api } = setup(prefix);
      api.fetchRemoteInfo.mockResolvedValueOnce({
        ...remoteSnapshot,
        compatible: false,
        dbCompatVersion: 7,
      });

      await act(() => result.current.onDownloadClick());

      expect(toastErrorMock).toHaveBeenCalledTimes(1);
      const message = toastErrorMock.mock.calls[0][0] as string;
      expect(message).toContain("protocol v2, database db-v7");
      expect(message).not.toContain("{{");
      expect(result.current.dialogType).toBeNull();
    });

    it("falls back to 'Unknown' when the remote has no database version", async () => {
      const { result, api } = setup(prefix);
      api.fetchRemoteInfo.mockResolvedValueOnce({
        ...remoteSnapshot,
        compatible: false,
        dbCompatVersion: null,
      });

      await act(() => result.current.onDownloadClick());

      expect(toastErrorMock.mock.calls[0][0]).toContain(
        `database ${en.common.unknown}`,
      );
    });

    it("tracks the fetching state while the remote info loads", async () => {
      const { result, api } = setup(prefix);
      let resolveFetch!: (info: RemoteSnapshotInfo) => void;
      api.fetchRemoteInfo.mockReturnValueOnce(
        new Promise((resolve) => {
          resolveFetch = resolve;
        }),
      );

      let pending!: Promise<void>;
      act(() => {
        pending = result.current.onDownloadClick();
      });
      expect(result.current.actionState).toBe("fetching_remote");

      await act(async () => {
        resolveFetch(remoteSnapshot);
        await pending;
      });
      expect(result.current.actionState).toBe("idle");
      expect(result.current.dialogType).toBe("download");
    });

    it("uploads after confirmation and invalidates only the settings query", async () => {
      const { result, api, invalidateSpy } = setup(prefix);

      await act(() => result.current.onUploadClick());
      await act(() => result.current.onUploadConfirm());

      expect(api.upload).toHaveBeenCalledTimes(1);
      expect(toastSuccessMock).toHaveBeenCalledWith(text("uploadSuccess"));
      expect(invalidateSpy).toHaveBeenCalledTimes(1);
      expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ["settings"] });
      expect(result.current.dialogType).toBeNull();
      expect(result.current.remoteInfo).toBeNull();
      expect(result.current.actionState).toBe("idle");
    });

    it("reports a failed upload", async () => {
      const { result, api, invalidateSpy } = setup(prefix);
      api.upload.mockRejectedValueOnce(new Error("boom"));

      await act(() => result.current.onUploadClick());
      await act(() => result.current.onUploadConfirm());

      expect(toastErrorMock).toHaveBeenCalledWith(
        text("uploadFailed").replace("{{error}}", "boom"),
      );
      expect(toastSuccessMock).not.toHaveBeenCalled();
      expect(invalidateSpy).not.toHaveBeenCalled();
      expect(result.current.actionState).toBe("idle");
    });

    it("downloads after confirmation and refreshes every query", async () => {
      const { result, api, invalidateSpy } = setup(prefix);

      await act(() => result.current.onDownloadClick());
      await act(() => result.current.onDownloadConfirm());

      expect(api.download).toHaveBeenCalledTimes(1);
      expect(toastSuccessMock).toHaveBeenCalledWith(text("downloadSuccess"));
      expect(invalidateSpy).toHaveBeenCalledTimes(1);
      expect(invalidateSpy).toHaveBeenCalledWith();
      expect(result.current.dialogType).toBeNull();
      expect(result.current.actionState).toBe("idle");
    });

    it("reports a failed download", async () => {
      const { result, api } = setup(prefix);
      api.download.mockRejectedValueOnce(new Error("boom"));

      await act(() => result.current.onDownloadClick());
      await act(() => result.current.onDownloadConfirm());

      expect(toastErrorMock).toHaveBeenCalledWith(
        text("downloadFailed").replace("{{error}}", "boom"),
      );
      expect(toastSuccessMock).not.toHaveBeenCalled();
      expect(result.current.actionState).toBe("idle");
    });

    it("closes the dialog and clears the remote info", async () => {
      const { result } = setup(prefix);

      await act(() => result.current.onDownloadClick());
      expect(result.current.remoteInfo).not.toBeNull();

      act(() => result.current.closeDialog());

      expect(result.current.dialogType).toBeNull();
      expect(result.current.remoteInfo).toBeNull();
    });
  },
);
