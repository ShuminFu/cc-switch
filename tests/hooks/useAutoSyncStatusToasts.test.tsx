import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  AUTO_SYNC_ERROR_RESHOW_MS,
  useAutoSyncStatusToasts,
} from "@/hooks/useAutoSyncStatusToasts";
import { emitTauriEvent } from "../msw/tauriMocks";
import { createTestQueryClient } from "../utils/testQueryClient";

const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options?.error === undefined ? key : `${key}|${String(options.error)}`,
  }),
}));

const WEBDAV_EVENT = "webdav-sync-status-updated";
const S3_EVENT = "s3-sync-status-updated";
const REMOTE_CHANGED_TEXT =
  "远端同步数据已被其他设备更新…… (Remote sync data was updated by another device ...)";

const remoteChanged = {
  source: "auto",
  status: "error",
  error: REMOTE_CHANGED_TEXT,
  errorCode: "sync.remote_changed",
};
const networkError = {
  source: "auto",
  status: "error",
  error: "network down",
};
const autoSuccess = { source: "auto", status: "success" };

interface ToastOptions {
  id?: string;
  duration?: number;
  closeButton?: boolean;
  action?: { label: string; onClick: () => void };
}

function lastToast(): { message: string; options: ToastOptions } {
  const call = toastErrorMock.mock.calls.at(-1);
  if (!call) throw new Error("no toast.error call");
  return { message: call[0] as string, options: call[1] as ToastOptions };
}

function renderToasts(onOpenSyncSettings = vi.fn()) {
  const queryClient = createTestQueryClient();
  const invalidateSpy = vi.spyOn(queryClient, "invalidateQueries");
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  const hook = renderHook(
    () => useAutoSyncStatusToasts({ onOpenSyncSettings }),
    {
      wrapper,
    },
  );
  return { ...hook, invalidateSpy, onOpenSyncSettings };
}

async function emit(event: string, payload: unknown) {
  await act(async () => {
    emitTauriEvent(event, payload);
  });
}

describe("useAutoSyncStatusToasts", () => {
  beforeEach(() => {
    toastErrorMock.mockReset();
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date("2026-03-01T08:00:00Z"));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("dedupes_repeated_auto_errors", async () => {
    const { invalidateSpy } = renderToasts();

    await emit(WEBDAV_EVENT, remoteChanged);
    await emit(WEBDAV_EVENT, remoteChanged);
    await emit(WEBDAV_EVENT, remoteChanged);

    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    // The settings refresh still happens for every event.
    expect(invalidateSpy).toHaveBeenCalledTimes(3);
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ["settings"] });
  });

  it("dedupes_repeated_errors_without_code_by_text", async () => {
    renderToasts();

    await emit(WEBDAV_EVENT, networkError);
    await emit(WEBDAV_EVENT, networkError);
    expect(toastErrorMock).toHaveBeenCalledTimes(1);
    expect(lastToast().message).toBe(
      "settings.webdavSync.autoSyncFailedToast|network down",
    );
    expect(lastToast().options).toMatchObject({
      id: "webdav-auto-sync-error",
      duration: 10_000,
      closeButton: true,
    });

    await emit(WEBDAV_EVENT, { ...networkError, error: "timeout" });
    expect(toastErrorMock).toHaveBeenCalledTimes(2);
  });

  it("success_resets_episode", async () => {
    renderToasts();

    await emit(WEBDAV_EVENT, remoteChanged);
    await emit(WEBDAV_EVENT, autoSuccess);
    await emit(WEBDAV_EVENT, remoteChanged);

    expect(toastErrorMock).toHaveBeenCalledTimes(2);
  });

  it("ignores_manual_and_unrelated_events", async () => {
    const { invalidateSpy } = renderToasts();

    await emit(WEBDAV_EVENT, null);
    await emit(WEBDAV_EVENT, { ...remoteChanged, source: "manual" });
    await emit(WEBDAV_EVENT, autoSuccess);

    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(invalidateSpy).toHaveBeenCalledTimes(3);
  });

  it("reshows_after_ten_minutes", async () => {
    renderToasts();

    await emit(WEBDAV_EVENT, remoteChanged);
    vi.setSystemTime(Date.now() + AUTO_SYNC_ERROR_RESHOW_MS - 1);
    await emit(WEBDAV_EVENT, remoteChanged);
    expect(toastErrorMock).toHaveBeenCalledTimes(1);

    vi.setSystemTime(Date.now() + 1);
    await emit(WEBDAV_EVENT, remoteChanged);
    expect(toastErrorMock).toHaveBeenCalledTimes(2);
  });

  it("different_code_replaces_toast", async () => {
    renderToasts();

    await emit(WEBDAV_EVENT, remoteChanged);
    await emit(WEBDAV_EVENT, {
      ...networkError,
      errorCode: "sync.blocking_task_failed",
    });

    expect(toastErrorMock).toHaveBeenCalledTimes(2);
    const [first, second] = toastErrorMock.mock.calls;
    expect((first[1] as ToastOptions).id).toBe("webdav-auto-sync-error");
    expect((second[1] as ToastOptions).id).toBe("webdav-auto-sync-error");
    expect(second[0]).toBe(
      "settings.webdavSync.autoSyncFailedToast|network down",
    );
  });

  it("generic_code_with_different_text_shows_again", async () => {
    renderToasts();
    // `webdav.http.status` covers every HTTP status: only the text tells them apart.
    const httpError = (status: string) => ({
      source: "auto",
      status: "error",
      error: `WebDAV GET failed: ${status}`,
      errorCode: "webdav.http.status",
    });

    await emit(WEBDAV_EVENT, httpError("401 Unauthorized"));
    await emit(WEBDAV_EVENT, httpError("401 Unauthorized"));
    expect(toastErrorMock).toHaveBeenCalledTimes(1);

    await emit(WEBDAV_EVENT, httpError("507 Insufficient Storage"));
    expect(toastErrorMock).toHaveBeenCalledTimes(2);
    expect(lastToast().message).toBe(
      "settings.webdavSync.autoSyncFailedToast|WebDAV GET failed: 507 Insufficient Storage",
    );

    // remote_changed is keyed by its code alone: its text names the remote
    // device and time, but the toast shows a fixed message.
    await emit(WEBDAV_EVENT, remoteChanged);
    await emit(WEBDAV_EVENT, {
      ...remoteChanged,
      error: `${REMOTE_CHANGED_TEXT} (later upload)`,
    });
    expect(toastErrorMock).toHaveBeenCalledTimes(3);
  });

  it("remote_changed_uses_localized_key_and_action", async () => {
    const { onOpenSyncSettings } = renderToasts();

    await emit(WEBDAV_EVENT, remoteChanged);
    const webdav = lastToast();
    expect(webdav.message).toBe("settings.webdavSync.remoteChangedToast");
    expect(webdav.message).not.toContain(REMOTE_CHANGED_TEXT);
    expect(webdav.options).toMatchObject({
      id: "webdav-auto-sync-error",
      duration: 10_000,
      closeButton: true,
    });
    expect(webdav.options.action?.label).toBe(
      "settings.webdavSync.remoteChangedToastAction",
    );
    webdav.options.action?.onClick();
    expect(onOpenSyncSettings).toHaveBeenCalledTimes(1);

    await emit(S3_EVENT, remoteChanged);
    const s3 = lastToast();
    expect(s3.message).toBe("settings.s3Sync.remoteChangedToast");
    expect(s3.options.id).toBe("s3-auto-sync-error");
    expect(s3.options.action?.label).toBe(
      "settings.s3Sync.remoteChangedToastAction",
    );
    s3.options.action?.onClick();
    expect(onOpenSyncSettings).toHaveBeenCalledTimes(2);
  });

  it("transports_are_independent", async () => {
    renderToasts();

    await emit(WEBDAV_EVENT, remoteChanged);
    await emit(S3_EVENT, remoteChanged);
    expect(toastErrorMock).toHaveBeenCalledTimes(2);
    expect(lastToast().options.id).toBe("s3-auto-sync-error");

    // A WebDAV success does not reset the S3 episode, and vice versa.
    await emit(WEBDAV_EVENT, autoSuccess);
    await emit(S3_EVENT, remoteChanged);
    expect(toastErrorMock).toHaveBeenCalledTimes(2);
    await emit(WEBDAV_EVENT, remoteChanged);
    expect(toastErrorMock).toHaveBeenCalledTimes(3);
    expect(lastToast().options.id).toBe("webdav-auto-sync-error");
  });
});
