import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import type {
  SyncConflictRemote,
  SyncEndpointChange,
  SyncMcpChange,
  SyncUploadOptions,
} from "@/lib/api/settings";
import type { RemoteSnapshotInfo } from "@/types";
import {
  errorMessage,
  warnEndpointChanges,
  type ActionState,
  type DialogType,
  type SyncI18nPrefix,
  type TranslateFn,
} from "./syncShared";

/** Backend commands one sync transport (WebDAV / S3) exposes. */
export interface SyncBackendApi<TSettings> {
  testConnection(
    settings: TSettings,
    preserveEmptySecret: boolean,
  ): Promise<unknown>;
  saveSettings(settings: TSettings, secretTouched: boolean): Promise<unknown>;
  fetchRemoteInfo(): Promise<RemoteSnapshotInfo | { empty: true }>;
  /** FIX-24: resolves with `status: "conflict"` when the remote changed. */
  upload(options?: SyncUploadOptions): Promise<{
    status?: string;
    remote?: SyncConflictRemote;
  }>;
  /** `fingerprint` approves a previously reported set of changes. */
  download(fingerprint?: string): Promise<{
    status?: string;
    endpointChanges?: SyncEndpointChange[];
    mcpChanges?: SyncMcpChange[];
    fingerprint?: string;
  }>;
}

export interface UseSyncBackendOptions<TSettings> {
  /** i18n namespace for toasts (`<prefix>.testSuccess`, ...). */
  prefix: SyncI18nPrefix;
  api: SyncBackendApi<TSettings>;
  /** Settings to submit, or `null` when a required field is missing. */
  buildSettings: () => TSettings | null;
  /** Toast shown when `buildSettings` returns `null`. */
  missingFieldKey: string;
  /** Whether the user re-entered the secret (password / secret key). */
  secretTouched: boolean;
  /** Interpolation values for `<prefix>.incompatibleVersion`. */
  incompatibleParams: (
    info: RemoteSnapshotInfo,
    t: TranslateFn,
  ) => Record<string, unknown>;
  onBeforeSave?: (settings: TSettings) => void;
  onSaveSucceeded?: () => void;
  onSaveFailed?: () => void;
}

const JUST_SAVED_MS = 2000;

/**
 * REF-15: the state machine shared by the WebDAV and S3 sync backends —
 * action state, dirty / "just saved" indicator, confirmation dialogs and the
 * test / save / upload / download handlers.
 */
export function useSyncBackend<TSettings>(
  options: UseSyncBackendOptions<TSettings>,
) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const optionsRef = useRef(options);
  optionsRef.current = options;
  const { prefix } = options;

  const [actionState, setActionState] = useState<ActionState>("idle");
  const [dirty, setDirty] = useState(false);
  const [justSaved, setJustSaved] = useState(false);
  const justSavedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [dialogType, setDialogType] = useState<DialogType>(null);
  const [remoteInfo, setRemoteInfo] = useState<RemoteSnapshotInfo | null>(null);
  const [endpointReview, setEndpointReview] = useState<{
    changes: SyncEndpointChange[];
    mcpChanges: SyncMcpChange[];
    fingerprint: string;
  } | null>(null);
  /** FIX-24: the remote snapshot an upload refused to overwrite. */
  const [conflictRemote, setConflictRemote] =
    useState<SyncConflictRemote | null>(null);

  // Cleanup justSaved timer on unmount
  useEffect(() => {
    return () => {
      if (justSavedTimerRef.current) clearTimeout(justSavedTimerRef.current);
    };
  }, []);

  const closeDialog = useCallback(() => {
    setDialogType(null);
    setRemoteInfo(null);
  }, []);

  /** Mark the form as edited and hide the "saved" indicator. */
  const markDirty = useCallback(() => {
    setDirty(true);
    setJustSaved(false);
    if (justSavedTimerRef.current) {
      clearTimeout(justSavedTimerRef.current);
      justSavedTimerRef.current = null;
    }
  }, []);

  const handleTest = useCallback(async () => {
    const { api, buildSettings, missingFieldKey, secretTouched } =
      optionsRef.current;
    const settings = buildSettings();
    if (!settings) {
      toast.error(t(missingFieldKey));
      return;
    }
    setActionState("testing");
    try {
      await api.testConnection(settings, !secretTouched);
      toast.success(t(`${prefix}.testSuccess`));
    } catch (error) {
      toast.error(t(`${prefix}.testFailed`, { error: errorMessage(error) }));
    } finally {
      setActionState("idle");
    }
  }, [prefix, t]);

  const handleSave = useCallback(async () => {
    const {
      api,
      buildSettings,
      missingFieldKey,
      secretTouched,
      onBeforeSave,
      onSaveSucceeded,
      onSaveFailed,
    } = optionsRef.current;
    const settings = buildSettings();
    if (!settings) {
      toast.error(t(missingFieldKey));
      return;
    }
    setActionState("saving");
    onBeforeSave?.(settings);
    try {
      await api.saveSettings(settings, secretTouched);
      setDirty(false);
      onSaveSucceeded?.();
      // Show "saved" indicator for 2 seconds
      setJustSaved(true);
      if (justSavedTimerRef.current) clearTimeout(justSavedTimerRef.current);
      justSavedTimerRef.current = setTimeout(() => {
        setJustSaved(false);
        justSavedTimerRef.current = null;
      }, JUST_SAVED_MS);
      await queryClient.invalidateQueries();
    } catch (error) {
      onSaveFailed?.();
      toast.error(t(`${prefix}.saveFailed`, { error: errorMessage(error) }));
      setActionState("idle");
      return;
    }

    // Auto-test connection after save
    setActionState("testing");
    try {
      await api.testConnection(settings, true);
      toast.success(t(`${prefix}.saveAndTestSuccess`));
    } catch (error) {
      toast.warning(
        t(`${prefix}.saveAndTestFailed`, { error: errorMessage(error) }),
      );
    } finally {
      setActionState("idle");
    }
  }, [prefix, queryClient, t]);

  /** Fetch remote info, then open upload confirmation dialog. */
  const handleUploadClick = useCallback(async () => {
    if (dirty) {
      toast.error(t(`${prefix}.unsavedChanges`));
      return;
    }
    setActionState("fetching_remote");
    try {
      const info = await optionsRef.current.api.fetchRemoteInfo();
      if ("empty" in info) {
        setRemoteInfo(null);
      } else {
        setRemoteInfo(info);
      }
      setDialogType("upload");
    } catch {
      setRemoteInfo(null);
      toast.error(t(`${prefix}.fetchRemoteFailed`));
      setActionState("idle");
      return;
    }
    setActionState("idle");
  }, [dirty, prefix, t]);

  /**
   * Upload. FIX-24: the backend refuses (status `conflict`) when the remote
   * holds a snapshot this upload may not overwrite; the conflict dialog then
   * offers "keep local" / "take remote".
   */
  const runUpload = useCallback(
    async (options: SyncUploadOptions) => {
      closeDialog();
      setActionState("uploading");
      try {
        const result = await optionsRef.current.api.upload(options);
        if (result?.status === "conflict") {
          setConflictRemote(result.remote ?? {});
          setDialogType("conflict");
          await queryClient.invalidateQueries();
          return;
        }
        setConflictRemote(null);
        toast.success(t(`${prefix}.uploadSuccess`));
        await queryClient.invalidateQueries();
      } catch (error) {
        toast.error(
          t(`${prefix}.uploadFailed`, { error: errorMessage(error) }),
        );
      } finally {
        setActionState("idle");
      }
    },
    [closeDialog, prefix, queryClient, t],
  );

  /** Actually perform the upload after user confirms. */
  const handleUploadConfirm = useCallback(async () => {
    if (dirty) {
      toast.error(t(`${prefix}.unsavedChanges`));
      return;
    }
    // Overwrite only the remote snapshot the dialog showed (FIX-24).
    await runUpload({ expectedSnapshotId: remoteInfo?.snapshotId });
  }, [dirty, prefix, remoteInfo, runUpload, t]);

  /** Fetch remote info, then open download confirmation dialog. */
  const handleDownloadClick = useCallback(async () => {
    if (dirty) {
      toast.error(t(`${prefix}.unsavedChanges`));
      return;
    }
    setActionState("fetching_remote");
    try {
      const { api, incompatibleParams } = optionsRef.current;
      const info = await api.fetchRemoteInfo();
      if ("empty" in info) {
        toast.info(t(`${prefix}.noRemoteData`));
        return;
      }
      if (!info.compatible) {
        toast.error(
          t(`${prefix}.incompatibleVersion`, incompatibleParams(info, t)),
        );
        return;
      }
      setRemoteInfo(info);
      setDialogType("download");
    } catch (error) {
      toast.error(
        t(`${prefix}.downloadFailed`, { error: errorMessage(error) }),
      );
    } finally {
      setActionState("idle");
    }
  }, [dirty, prefix, t]);

  /**
   * Run the download. SEC-02: when the remote snapshot would change provider
   * endpoints, the backend applies nothing and returns the changes; the user
   * must approve that exact set in the review dialog before the swap.
   */
  const runDownload = useCallback(
    async (fingerprint?: string) => {
      closeDialog();
      setActionState("downloading");
      try {
        const result = await optionsRef.current.api.download(fingerprint);
        if (result.status === "confirmation_required" && result.fingerprint) {
          setEndpointReview({
            changes: result.endpointChanges ?? [],
            mcpChanges: result.mcpChanges ?? [],
            fingerprint: result.fingerprint,
          });
          setDialogType("endpoint_review");
          return;
        }
        setEndpointReview(null);
        setConflictRemote(null);
        toast.success(t(`${prefix}.downloadSuccess`));
        warnEndpointChanges(result.endpointChanges, t);
        await queryClient.invalidateQueries();
      } catch (error) {
        toast.error(
          t(`${prefix}.downloadFailed`, { error: errorMessage(error) }),
        );
      } finally {
        setActionState("idle");
      }
    },
    [closeDialog, prefix, queryClient, t],
  );

  /** Approve the reviewed endpoint changes and apply the snapshot. */
  const handleEndpointReviewConfirm = useCallback(async () => {
    const review = endpointReview;
    if (!review) return;
    await runDownload(review.fingerprint);
  }, [endpointReview, runDownload]);

  const handleEndpointReviewCancel = useCallback(() => {
    setEndpointReview(null);
    closeDialog();
  }, [closeDialog]);

  /** Actually perform the download after user confirms. */
  const handleDownloadConfirm = useCallback(async () => {
    if (dirty) {
      toast.error(t(`${prefix}.unsavedChanges`));
      return;
    }
    await runDownload();
  }, [dirty, prefix, runDownload, t]);

  /** FIX-24: open the conflict dialog (e.g. from the sync card banner). */
  const openConflict = useCallback((remote?: SyncConflictRemote | null) => {
    setConflictRemote(remote ?? {});
    setDialogType("conflict");
  }, []);

  /** FIX-24 "keep local": overwrite the remote snapshot on purpose. */
  const handleConflictKeepLocal = useCallback(async () => {
    if (dirty) {
      toast.error(t(`${prefix}.unsavedChanges`));
      return;
    }
    await runUpload({ force: true });
  }, [dirty, prefix, runUpload, t]);

  /** FIX-24 "take remote": download (with the SEC-02/07 review). */
  const handleConflictTakeRemote = useCallback(async () => {
    if (dirty) {
      toast.error(t(`${prefix}.unsavedChanges`));
      return;
    }
    await runDownload();
  }, [dirty, prefix, runDownload, t]);

  const handleConflictCancel = useCallback(() => {
    closeDialog();
  }, [closeDialog]);

  return {
    prefix,
    actionState,
    isLoading: actionState !== "idle",
    dirty,
    justSaved,
    markDirty,
    dialogType,
    setDialogType,
    closeDialog,
    remoteInfo,
    handleTest,
    handleSave,
    handleUploadClick,
    handleUploadConfirm,
    handleDownloadClick,
    handleDownloadConfirm,
    endpointReview,
    handleEndpointReviewConfirm,
    handleEndpointReviewCancel,
    conflictRemote,
    openConflict,
    handleConflictKeepLocal,
    handleConflictTakeRemote,
    handleConflictCancel,
  };
}

export type SyncBackendState = ReturnType<typeof useSyncBackend>;
