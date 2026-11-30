import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import type { SyncEndpointChange } from "@/lib/api/settings";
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
  upload(): Promise<unknown>;
  /** `fingerprint` approves a previously reported set of endpoint changes. */
  download(fingerprint?: string): Promise<{
    status?: string;
    endpointChanges?: SyncEndpointChange[];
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
    fingerprint: string;
  } | null>(null);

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

  /** Actually perform the upload after user confirms. */
  const handleUploadConfirm = useCallback(async () => {
    if (dirty) {
      toast.error(t(`${prefix}.unsavedChanges`));
      return;
    }
    closeDialog();
    setActionState("uploading");
    try {
      await optionsRef.current.api.upload();
      toast.success(t(`${prefix}.uploadSuccess`));
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(t(`${prefix}.uploadFailed`, { error: errorMessage(error) }));
    } finally {
      setActionState("idle");
    }
  }, [closeDialog, dirty, prefix, queryClient, t]);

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
            fingerprint: result.fingerprint,
          });
          setDialogType("endpoint_review");
          return;
        }
        setEndpointReview(null);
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
  };
}

export type SyncBackendState = ReturnType<typeof useSyncBackend>;
