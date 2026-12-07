import { useCallback, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import type { RemoteSnapshotInfo } from "@/types";

/**
 * Shared upload/download flow of the cloud sync settings (WebDAV and S3):
 * unsaved-changes guard → fetch remote snapshot info → confirmation dialog →
 * transfer → toast + query invalidation.
 */

export type RemoteSyncActionState =
  | "idle"
  | "fetching_remote"
  | "uploading"
  | "downloading";

export type RemoteSyncDialogType = "upload" | "download" | null;

export interface RemoteSyncApi {
  fetchRemoteInfo: () => Promise<RemoteSnapshotInfo | { empty: true }>;
  upload: () => Promise<unknown>;
  download: () => Promise<unknown>;
}

/** i18n namespaces the hook builds its message keys from. */
export const REMOTE_SYNC_I18N_PREFIXES = [
  "settings.webdavSync",
  "settings.s3Sync",
] as const;

export type RemoteSyncI18nPrefix = (typeof REMOTE_SYNC_I18N_PREFIXES)[number];

/**
 * Message keys resolved as `${i18nPrefix}.${key}`. They are template-literal
 * keys, so tests/i18n/dynamicKeys.test.ts checks them for every prefix.
 */
export const REMOTE_SYNC_MESSAGE_KEYS = [
  "unsavedChanges",
  "fetchRemoteFailed",
  "noRemoteData",
  "incompatibleVersion",
  "uploadSuccess",
  "uploadFailed",
  "downloadSuccess",
  "downloadFailed",
] as const;

type RemoteSyncMessageKey = (typeof REMOTE_SYNC_MESSAGE_KEYS)[number];

export interface UseRemoteSyncActionsOptions {
  api: RemoteSyncApi;
  i18nPrefix: RemoteSyncI18nPrefix;
  /** Unsaved form changes; read at click and at confirm time. */
  dirty: boolean;
}

export interface UseRemoteSyncActionsResult {
  actionState: RemoteSyncActionState;
  dialogType: RemoteSyncDialogType;
  remoteInfo: RemoteSnapshotInfo | null;
  closeDialog: () => void;
  onUploadClick: () => Promise<void>;
  onUploadConfirm: () => Promise<void>;
  onDownloadClick: () => Promise<void>;
  onDownloadConfirm: () => Promise<void>;
}

export function formatDbCompatVersion(version?: number | null): string | null {
  return typeof version === "number" ? `db-v${version}` : null;
}

function errorText(error: unknown): string {
  return (error as Error)?.message ?? String(error);
}

export function useRemoteSyncActions({
  api,
  i18nPrefix,
  dirty,
}: UseRemoteSyncActionsOptions): UseRemoteSyncActionsResult {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [actionState, setActionState] = useState<RemoteSyncActionState>("idle");
  const [dialogType, setDialogType] = useState<RemoteSyncDialogType>(null);
  const [remoteInfo, setRemoteInfo] = useState<RemoteSnapshotInfo | null>(null);

  // Updated on every render so that a form edit made while the confirmation
  // dialog is open still blocks the transfer.
  const dirtyRef = useRef(dirty);
  dirtyRef.current = dirty;
  const apiRef = useRef(api);
  apiRef.current = api;

  const message = useCallback(
    (key: RemoteSyncMessageKey, options?: Record<string, unknown>) =>
      t(`${i18nPrefix}.${key}`, options),
    [i18nPrefix, t],
  );

  /** Toasts and returns true when there are unsaved changes. */
  const blockIfDirty = useCallback(() => {
    if (!dirtyRef.current) return false;
    toast.error(message("unsavedChanges"));
    return true;
  }, [message]);

  const closeDialog = useCallback(() => {
    setDialogType(null);
    setRemoteInfo(null);
  }, []);

  /** Fetch remote info, then open the upload confirmation dialog. */
  const onUploadClick = useCallback(async () => {
    if (blockIfDirty()) return;
    setActionState("fetching_remote");
    try {
      const info = await apiRef.current.fetchRemoteInfo();
      // No remote snapshot yet is fine for an upload.
      setRemoteInfo("empty" in info ? null : info);
      setDialogType("upload");
    } catch {
      setRemoteInfo(null);
      toast.error(message("fetchRemoteFailed"));
    } finally {
      setActionState("idle");
    }
  }, [blockIfDirty, message]);

  /** Perform the upload after the user confirmed. */
  const onUploadConfirm = useCallback(async () => {
    if (blockIfDirty()) return;
    closeDialog();
    setActionState("uploading");
    try {
      await apiRef.current.upload();
      toast.success(message("uploadSuccess"));
      // An upload only changes the sync status kept in the settings.
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
    } catch (error) {
      toast.error(message("uploadFailed", { error: errorText(error) }));
    } finally {
      setActionState("idle");
    }
  }, [blockIfDirty, closeDialog, message, queryClient]);

  /** Fetch remote info, check compatibility, then open the download dialog. */
  const onDownloadClick = useCallback(async () => {
    if (blockIfDirty()) return;
    setActionState("fetching_remote");
    try {
      const info = await apiRef.current.fetchRemoteInfo();
      if ("empty" in info) {
        toast.info(message("noRemoteData"));
        return;
      }
      if (!info.compatible) {
        toast.error(
          message("incompatibleVersion", {
            protocolVersion: info.protocolVersion,
            dbCompatVersion:
              formatDbCompatVersion(info.dbCompatVersion) ??
              t("common.unknown"),
          }),
        );
        return;
      }
      setRemoteInfo(info);
      setDialogType("download");
    } catch (error) {
      toast.error(message("downloadFailed", { error: errorText(error) }));
    } finally {
      setActionState("idle");
    }
  }, [blockIfDirty, message, t]);

  /** Perform the download after the user confirmed. */
  const onDownloadConfirm = useCallback(async () => {
    if (blockIfDirty()) return;
    closeDialog();
    setActionState("downloading");
    try {
      await apiRef.current.download();
      toast.success(message("downloadSuccess"));
      // A download replaces the local database: refresh everything.
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(message("downloadFailed", { error: errorText(error) }));
    } finally {
      setActionState("idle");
    }
  }, [blockIfDirty, closeDialog, message, queryClient]);

  return {
    actionState,
    dialogType,
    remoteInfo,
    closeDialog,
    onUploadClick,
    onUploadConfirm,
    onDownloadClick,
    onDownloadConfirm,
  };
}
