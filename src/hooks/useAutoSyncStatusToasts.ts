import { useRef } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { toast } from "sonner";
import { useQueryClient } from "@tanstack/react-query";
import { useTauriEvent } from "@/hooks/useTauriEvent";

/** Payload of the `webdav-sync-status-updated` / `s3-sync-status-updated` events. */
export interface SyncStatusUpdatedPayload {
  source?: string;
  status?: string;
  error?: string;
  /** Localized error key from the backend (e.g. `sync.remote_changed`), when the error has one. */
  errorCode?: string;
}

type AutoSyncTransport = "webdav" | "s3";

/** An identical auto-sync error is shown again after this long, even without a success in between. */
export const AUTO_SYNC_ERROR_RESHOW_MS = 10 * 60 * 1000;
export const AUTO_SYNC_ERROR_TOAST_DURATION_MS = 10_000;
export const REMOTE_CHANGED_ERROR_CODE = "sync.remote_changed";

interface TransportConfig {
  event: string;
  toastId: string;
  failedText: (t: TFunction, error: string) => string;
  remoteChangedText: (t: TFunction) => string;
  openSettingsLabel: (t: TFunction) => string;
}

// Literal t() keys, so the i18n key scans can see them.
const TRANSPORTS: Record<AutoSyncTransport, TransportConfig> = {
  webdav: {
    event: "webdav-sync-status-updated",
    toastId: "webdav-auto-sync-error",
    failedText: (t, error) =>
      t("settings.webdavSync.autoSyncFailedToast", { error }),
    remoteChangedText: (t) => t("settings.webdavSync.remoteChangedToast"),
    openSettingsLabel: (t) => t("settings.webdavSync.remoteChangedToastAction"),
  },
  s3: {
    event: "s3-sync-status-updated",
    toastId: "s3-auto-sync-error",
    failedText: (t, error) =>
      t("settings.s3Sync.autoSyncFailedToast", { error }),
    remoteChangedText: (t) => t("settings.s3Sync.remoteChangedToast"),
    openSettingsLabel: (t) => t("settings.s3Sync.remoteChangedToastAction"),
  },
};

interface ShownError {
  /** `errorCode`, or the error text when there is no code. */
  key: string;
  shownAt: number;
}

export interface UseAutoSyncStatusToastsOptions {
  /** Opens Settings where Cloud Sync lives (the action of the remote-changed toast). */
  onOpenSyncSettings: () => void;
}

/**
 * Listens to the auto-sync status events of both transports, refreshes the
 * settings query on every event, and shows at most one error toast per
 * failure episode: an identical error (same `errorCode`, or same text) stays
 * hidden until an auto upload of that transport succeeds or
 * {@link AUTO_SYNC_ERROR_RESHOW_MS} have passed since it was shown. A
 * different error replaces the toast (stable id per transport).
 */
export function useAutoSyncStatusToasts({
  onOpenSyncSettings,
}: UseAutoSyncStatusToastsOptions): void {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const lastShownRef = useRef<Record<AutoSyncTransport, ShownError | null>>({
    webdav: null,
    s3: null,
  });
  const onOpenSyncSettingsRef = useRef(onOpenSyncSettings);
  onOpenSyncSettingsRef.current = onOpenSyncSettings;

  const showAutoSyncToast = (
    transport: AutoSyncTransport,
    payload: SyncStatusUpdatedPayload,
  ) => {
    if (payload.source !== "auto") return;
    if (payload.status === "success") {
      lastShownRef.current[transport] = null;
      return;
    }
    if (payload.status !== "error") return;

    const key = payload.errorCode || payload.error || "";
    const now = Date.now();
    const last = lastShownRef.current[transport];
    if (
      last &&
      last.key === key &&
      now - last.shownAt < AUTO_SYNC_ERROR_RESHOW_MS
    ) {
      return;
    }
    lastShownRef.current[transport] = { key, shownAt: now };

    const config = TRANSPORTS[transport];
    const options = {
      id: config.toastId,
      duration: AUTO_SYNC_ERROR_TOAST_DURATION_MS,
      closeButton: true,
    };
    if (payload.errorCode === REMOTE_CHANGED_ERROR_CODE) {
      toast.error(config.remoteChangedText(t), {
        ...options,
        action: {
          label: config.openSettingsLabel(t),
          onClick: () => onOpenSyncSettingsRef.current(),
        },
      });
      return;
    }
    toast.error(
      config.failedText(t, payload.error || t("common.unknown")),
      options,
    );
  };

  const handleEvent = async (
    transport: AutoSyncTransport,
    payload: SyncStatusUpdatedPayload | null | undefined,
  ) => {
    // Decide synchronously on arrival, so rapid repeats are deduped in order.
    showAutoSyncToast(transport, payload ?? {});
    await queryClient.invalidateQueries({ queryKey: ["settings"] });
  };

  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    TRANSPORTS.webdav.event,
    (payload) => handleEvent("webdav", payload),
  );
  useTauriEvent<SyncStatusUpdatedPayload | null | undefined>(
    TRANSPORTS.s3.event,
    (payload) => handleEvent("s3", payload),
  );
}
