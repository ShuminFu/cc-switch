/**
 * Form and action state of one cloud sync backend (CCS-609).
 *
 * WebDAV and S3 share the whole flow (test, save + auto-test, fetch remote
 * info → confirm → upload/download, conflict and re-initialise hand-off);
 * what differs per backend lives in the adapters below.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { useQueryClient } from "@tanstack/react-query";
import { queryKeys } from "@/lib/query/keys";
import {
  invalidateAfterDataReplace,
  invalidateSyncSettings,
} from "@/lib/query/invalidation";
import { toast } from "sonner";
import { settingsApi } from "@/lib/api";
import {
  DEFAULT_S3_PRESET,
  WEBDAV_PRESETS,
  detectWebdavPreset,
} from "@/config/syncPresets";
import {
  isSyncConflictError,
  stripSyncConflictMarker,
  syncReinitReason,
  type SyncReinitReason,
} from "@/lib/syncConflict";
import {
  backendErrorText,
  extractErrorCode,
  extractErrorMessage,
} from "@/utils/errorUtils";

/** Backend code: a new remote needs a passphrase or the opt-out (CCS-914). */
export const E2E_REQUIRED_CODE = "sync.e2e_passphrase_required";
import type {
  RemoteSnapshotInfo,
  S3SyncSettings,
  WebDavSyncSettings,
} from "@/types";

export type SyncKind = "webdav" | "s3";

export type SyncActionState =
  | "idle"
  | "testing"
  | "saving"
  | "uploading"
  | "downloading"
  | "fetching_remote";

export interface WebdavSyncForm {
  baseUrl: string;
  username: string;
  password: string;
  remoteRoot: string;
  profile: string;
  autoSync: boolean;
  /** Plain http to a non-loopback host (CCS-914). */
  allowInsecureHttp: boolean;
}

export interface S3SyncForm {
  region: string;
  bucket: string;
  accessKeyId: string;
  secretAccessKey: string;
  endpoint: string;
  remoteRoot: string;
  profile: string;
  autoSync: boolean;
  enabled: boolean;
}

interface SyncBackendTypes {
  webdav: { form: WebdavSyncForm; settings: WebDavSyncSettings };
  s3: { form: S3SyncForm; settings: S3SyncSettings };
}

export type SyncForm<K extends SyncKind> = SyncBackendTypes[K]["form"];
export type SyncSettings<K extends SyncKind> = SyncBackendTypes[K]["settings"];

const DEFAULT_REMOTE_ROOT = "cc-switch-sync";
const DEFAULT_PROFILE = "default";

export function formatDbCompatVersion(version?: number | null): string | null {
  return typeof version === "number" ? `db-v${version}` : null;
}

interface SyncBackendAdapter<K extends SyncKind> {
  /** i18n namespace of the backend's copy. */
  ns: string;
  /** i18n key shown when a required field is missing. */
  missingKey: string;
  /** Form field holding the secret (sent empty when untouched). */
  secretField: keyof SyncForm<K>;
  /** Show the remote path, db version and legacy layout in the dialogs. */
  detailedRemoteInfo: boolean;
  /** Turning auto-sync on asks for the one-time confirmation first. */
  confirmAutoSync: boolean;
  formFromConfig(config?: SyncSettings<K>): SyncForm<K>;
  /** `null` when a required field is missing. */
  toSettings(form: SyncForm<K>, secretTouched: boolean): SyncSettings<K> | null;
  hasSavedConfig(config?: SyncSettings<K>): boolean;
  /** Preset selected before any config is known. */
  defaultPreset: string;
  /** Preset derived from the saved config (`undefined`: keep the current). */
  presetFromConfig(config?: SyncSettings<K>): string | undefined;
  /** Form changes of a preset selection (`null`: nothing changes). */
  applyPreset(id: string): Partial<SyncForm<K>> | null;
  remotePath(form: SyncForm<K>): string;
  incompatibleParams(
    info: RemoteSnapshotInfo,
    t: TFunction,
  ): Record<string, unknown>;
  /**
   * Identity of a saved config: the secret typed before saving is kept for
   * the single post-save refresh that returns the same config redacted.
   */
  secretPreservationKey?(settings: SyncSettings<K>): string;
  api: {
    test(
      settings: SyncSettings<K>,
      preserveEmptySecret: boolean,
    ): Promise<unknown>;
    save(
      settings: SyncSettings<K>,
      secretTouched: boolean,
      plaintextOptOut: boolean,
    ): Promise<unknown>;
    fetchRemoteInfo(): Promise<RemoteSnapshotInfo | { empty: true }>;
    upload(force?: boolean, reinitialize?: boolean): Promise<unknown>;
    download(): Promise<unknown>;
  };
}

const webdavAdapter: SyncBackendAdapter<"webdav"> = {
  ns: "settings.webdavSync",
  missingKey: "settings.webdavSync.missingUrl",
  secretField: "password",
  detailedRemoteInfo: true,
  confirmAutoSync: true,
  formFromConfig: (config) => ({
    baseUrl: config?.baseUrl ?? "",
    username: config?.username ?? "",
    password: config?.password ?? "",
    remoteRoot: config?.remoteRoot ?? DEFAULT_REMOTE_ROOT,
    profile: config?.profile ?? DEFAULT_PROFILE,
    autoSync: config?.autoSync ?? false,
    allowInsecureHttp: config?.allowInsecureHttp ?? false,
  }),
  toSettings: (form, secretTouched) => {
    const baseUrl = form.baseUrl.trim();
    if (!baseUrl) return null;
    return {
      enabled: true,
      baseUrl,
      username: form.username.trim(),
      // An untouched password is sent empty: the backend keeps the saved one.
      password: secretTouched ? form.password : "",
      remoteRoot: form.remoteRoot.trim() || DEFAULT_REMOTE_ROOT,
      profile: form.profile.trim() || DEFAULT_PROFILE,
      autoSync: form.autoSync,
      allowInsecureHttp: form.allowInsecureHttp,
    };
  },
  hasSavedConfig: (config) =>
    Boolean(config?.baseUrl?.trim() && config?.username?.trim()),
  defaultPreset: "custom",
  presetFromConfig: (config) => detectWebdavPreset(config?.baseUrl ?? ""),
  applyPreset: (id) => {
    const preset = WEBDAV_PRESETS.find((p) => p.id === id);
    return preset?.baseUrl ? { baseUrl: preset.baseUrl } : null;
  },
  remotePath: (form) =>
    `/${form.remoteRoot.trim() || DEFAULT_REMOTE_ROOT}/v2/db-v6/${form.profile.trim() || DEFAULT_PROFILE}`,
  incompatibleParams: (info, t) => ({
    protocolVersion: info.protocolVersion,
    dbCompatVersion:
      formatDbCompatVersion(info.dbCompatVersion) ?? t("common.unknown"),
  }),
  secretPreservationKey: (settings) =>
    JSON.stringify({
      baseUrl: settings.baseUrl ?? "",
      username: settings.username ?? "",
      remoteRoot: settings.remoteRoot ?? DEFAULT_REMOTE_ROOT,
      profile: settings.profile ?? DEFAULT_PROFILE,
    }),
  api: {
    test: (settings, preserve) =>
      settingsApi.webdavTestConnection(settings, preserve),
    save: (settings, touched, optOut) =>
      settingsApi.webdavSyncSaveSettings(settings, touched, optOut),
    fetchRemoteInfo: () => settingsApi.webdavSyncFetchRemoteInfo(),
    upload: (...args) => settingsApi.webdavSyncUpload(...args),
    download: () => settingsApi.webdavSyncDownload(),
  },
};

const s3Adapter: SyncBackendAdapter<"s3"> = {
  ns: "settings.s3Sync",
  missingKey: "settings.s3Sync.missingBucket",
  secretField: "secretAccessKey",
  detailedRemoteInfo: false,
  confirmAutoSync: false,
  formFromConfig: (config) => ({
    region: config?.region ?? "",
    bucket: config?.bucket ?? "",
    accessKeyId: config?.accessKeyId ?? "",
    secretAccessKey: config?.secretAccessKey ?? "",
    endpoint: config?.endpoint ?? "",
    remoteRoot: config?.remoteRoot ?? DEFAULT_REMOTE_ROOT,
    profile: config?.profile ?? DEFAULT_PROFILE,
    autoSync: config?.autoSync ?? false,
    enabled: config?.enabled ?? false,
  }),
  toSettings: (form) => {
    const settings: S3SyncSettings = {
      enabled: form.enabled,
      autoSync: form.autoSync,
      region: form.region.trim(),
      bucket: form.bucket.trim(),
      accessKeyId: form.accessKeyId.trim(),
      secretAccessKey: form.secretAccessKey,
      endpoint: form.endpoint.trim() || undefined,
      remoteRoot: form.remoteRoot.trim() || DEFAULT_REMOTE_ROOT,
      profile: form.profile.trim() || DEFAULT_PROFILE,
    };
    return settings.bucket ? settings : null;
  },
  hasSavedConfig: (config) =>
    Boolean(config?.bucket?.trim() && config?.accessKeyId?.trim()),
  defaultPreset: DEFAULT_S3_PRESET,
  presetFromConfig: () => undefined,
  applyPreset: () => ({}),
  remotePath: (form) =>
    `${form.bucket.trim() || "bucket"}/${form.remoteRoot.trim() || DEFAULT_REMOTE_ROOT}/v2/db-v6/${form.profile.trim() || DEFAULT_PROFILE}`,
  incompatibleParams: (info) => ({ version: info.version }),
  api: {
    test: (settings, preserve) =>
      settingsApi.s3TestConnection(settings, preserve),
    save: (settings, touched, optOut) =>
      settingsApi.s3SyncSaveSettings(settings, touched, optOut),
    fetchRemoteInfo: () => settingsApi.s3SyncFetchRemoteInfo(),
    upload: (...args) => settingsApi.s3SyncUpload(...args),
    download: () => settingsApi.s3SyncDownload(),
  },
};

const SYNC_BACKENDS: { [K in SyncKind]: SyncBackendAdapter<K> } = {
  webdav: webdavAdapter,
  s3: s3Adapter,
};

export interface UseSyncBackendOptions<K extends SyncKind> {
  config?: SyncSettings<K>;
  /** One-time auto-sync confirmation already given (WebDAV). */
  autoSyncConfirmed?: boolean;
  /** Turning auto-sync on needs the confirmation dialog. */
  onAutoSyncConfirmRequired?: () => void;
  /** The remote changed or was rolled back (CCS-302/CCS-403). */
  onConflict: (kind: K, detail: string) => void;
  /** The remote must be re-initialised (CCS-403/CCS-404). */
  onReinit: (kind: K, reason: SyncReinitReason) => void;
}

export function useSyncBackend<K extends SyncKind>(
  kind: K,
  {
    config,
    autoSyncConfirmed,
    onAutoSyncConfirmRequired,
    onConflict,
    onReinit,
  }: UseSyncBackendOptions<K>,
) {
  const adapter = SYNC_BACKENDS[kind] as SyncBackendAdapter<K>;
  const { ns, api } = adapter;
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  const [form, setForm] = useState<SyncForm<K>>(() =>
    adapter.formFromConfig(config),
  );
  const [presetId, setPresetId] = useState<string>(
    () => adapter.presetFromConfig(config) ?? adapter.defaultPreset,
  );
  const [actionState, setActionState] = useState<SyncActionState>("idle");
  const [dirty, setDirty] = useState(false);
  const [secretTouched, setSecretTouched] = useState(false);
  const [justSaved, setJustSaved] = useState(false);
  const [dialog, setDialog] = useState<"upload" | "download" | null>(null);
  const [remoteInfo, setRemoteInfo] = useState<RemoteSnapshotInfo | null>(null);
  const justSavedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingSecretRef = useRef<{ key: string; secret: string } | null>(null);

  useEffect(
    () => () => {
      if (justSavedTimerRef.current) clearTimeout(justSavedTimerRef.current);
    },
    [],
  );

  // Follow the saved config, but not while the user is editing.
  useEffect(() => {
    if (!config || dirty) return;
    const next = adapter.formFromConfig(config);
    const field = adapter.secretField;
    const pending = pendingSecretRef.current;
    pendingSecretRef.current = null;
    if (
      !next[field] &&
      pending?.secret &&
      adapter.secretPreservationKey?.(config) === pending.key
    ) {
      next[field] = pending.secret as SyncForm<K>[typeof field];
    }
    setForm(next);
    setSecretTouched(false);
    const preset = adapter.presetFromConfig(config);
    if (preset !== undefined) setPresetId(preset);
  }, [adapter, config, dirty]);

  const markDirty = useCallback(() => {
    setDirty(true);
    setJustSaved(false);
    if (justSavedTimerRef.current) {
      clearTimeout(justSavedTimerRef.current);
      justSavedTimerRef.current = null;
    }
  }, []);

  const updateField = useCallback(
    <F extends keyof SyncForm<K>>(field: F, value: SyncForm<K>[F]) => {
      setForm((prev) => ({ ...prev, [field]: value }));
      if (field === adapter.secretField) setSecretTouched(true);
      markDirty();
    },
    [adapter, markDirty],
  );

  /** Change the form without marking it dirty (settings saved elsewhere). */
  const patchForm = useCallback((patch: Partial<SyncForm<K>>) => {
    setForm((prev) => ({ ...prev, ...patch }));
  }, []);

  const selectPreset = useCallback(
    (id: string) => {
      setPresetId(id);
      const patch = adapter.applyPreset(id);
      if (!patch) return;
      setForm((prev) => ({ ...prev, ...patch }));
      markDirty();
    },
    [adapter, markDirty],
  );

  const setAutoSync = useCallback(
    (checked: boolean) => {
      if (checked && adapter.confirmAutoSync && !autoSyncConfirmed) {
        onAutoSyncConfirmRequired?.();
        return;
      }
      updateField("autoSync", checked as SyncForm<K>["autoSync"]);
    },
    [adapter, autoSyncConfirmed, onAutoSyncConfirmRequired, updateField],
  );

  const test = useCallback(async () => {
    const settings = adapter.toSettings(form, secretTouched);
    if (!settings) {
      toast.error(t(adapter.missingKey));
      return;
    }
    setActionState("testing");
    try {
      await api.test(settings, !secretTouched);
      toast.success(t(`${ns}.testSuccess`));
    } catch (error) {
      toast.error(t(`${ns}.testFailed`, { error: backendErrorText(error, t) }));
    } finally {
      setActionState("idle");
    }
  }, [adapter, api, form, ns, secretTouched, t]);

  // CCS-914: a new remote asks for a passphrase (or an explicit opt-out).
  const [encryptionPrompt, setEncryptionPrompt] = useState(false);

  const save = useCallback(
    async (plaintextOptOut = false) => {
      const settings = adapter.toSettings(form, secretTouched);
      if (!settings) {
        toast.error(t(adapter.missingKey));
        return;
      }
      setActionState("saving");
      const secret = String(form[adapter.secretField] ?? "");
      pendingSecretRef.current =
        adapter.secretPreservationKey && secret
          ? { key: adapter.secretPreservationKey(settings), secret }
          : null;
      try {
        await api.save(settings, secretTouched, plaintextOptOut);
        setDirty(false);
        setSecretTouched(false);
        // "Saved" indicator for 2 seconds.
        setJustSaved(true);
        if (justSavedTimerRef.current) clearTimeout(justSavedTimerRef.current);
        justSavedTimerRef.current = setTimeout(() => {
          setJustSaved(false);
          justSavedTimerRef.current = null;
        }, 2000);
        // Only the settings changed; the connection test need not wait.
        void invalidateSyncSettings(queryClient);
      } catch (error) {
        pendingSecretRef.current = null;
        setActionState("idle");
        if (extractErrorCode(error) === E2E_REQUIRED_CODE) {
          setEncryptionPrompt(true);
          return;
        }
        toast.error(
          t(`${ns}.saveFailed`, { error: backendErrorText(error, t) }),
        );
        return;
      }

      // Auto-test the connection after saving.
      setActionState("testing");
      try {
        await api.test(settings, true);
        toast.success(t(`${ns}.saveAndTestSuccess`));
      } catch (error) {
        toast.warning(
          t(`${ns}.saveAndTestFailed`, { error: backendErrorText(error, t) }),
        );
      } finally {
        setActionState("idle");
      }
    },
    [adapter, api, form, ns, queryClient, secretTouched, t],
  );

  /** Sets the sync passphrase, then saves the new remote encrypted. */
  const saveWithPassphrase = useCallback(
    async (passphrase: string) => {
      try {
        await settingsApi.setSyncPassphrase(passphrase);
      } catch (error) {
        toast.error(backendErrorText(error, t));
        return;
      }
      setEncryptionPrompt(false);
      await queryClient.invalidateQueries({
        queryKey: queryKeys.syncEncryptionStatus,
      });
      await save();
    },
    [queryClient, save, t],
  );

  /** The explicit opt-out: saves the new remote without encryption. */
  const saveWithoutEncryption = useCallback(async () => {
    setEncryptionPrompt(false);
    await save(true);
  }, [save]);

  const closeDialog = useCallback(() => {
    setDialog(null);
    setRemoteInfo(null);
  }, []);

  /** Fetch remote info, then open the upload confirmation. */
  const requestUpload = useCallback(async () => {
    if (dirty) {
      toast.error(t(`${ns}.unsavedChanges`));
      return;
    }
    setActionState("fetching_remote");
    try {
      const info = await api.fetchRemoteInfo();
      setRemoteInfo("empty" in info ? null : info);
      setDialog("upload");
    } catch {
      setRemoteInfo(null);
      toast.error(t(`${ns}.fetchRemoteFailed`));
    }
    setActionState("idle");
  }, [api, dirty, ns, t]);

  /** Upload; a remote conflict opens the conflict dialog (CCS-302). */
  const runUpload = useCallback(
    async (force: boolean, reinitialize = false) => {
      setActionState("uploading");
      try {
        if (reinitialize) {
          await api.upload(true, true);
        } else {
          await api.upload(force);
        }
        toast.success(t(`${ns}.uploadSuccess`));
        // Upload changes the sync status and the remote snapshots only.
        void invalidateSyncSettings(queryClient);
        void queryClient.invalidateQueries({
          queryKey: queryKeys.remoteSnapshots(kind),
        });
      } catch (error) {
        const reason = reinitialize ? null : syncReinitReason(error);
        if (reason) {
          onReinit(kind, reason);
        } else if (!force && isSyncConflictError(error)) {
          onConflict(kind, stripSyncConflictMarker(extractErrorMessage(error)));
        } else {
          toast.error(
            t(`${ns}.uploadFailed`, { error: backendErrorText(error, t) }),
          );
        }
      } finally {
        setActionState("idle");
      }
    },
    [api, kind, ns, onConflict, onReinit, queryClient, t],
  );

  const confirmUpload = useCallback(async () => {
    if (dirty) {
      toast.error(t(`${ns}.unsavedChanges`));
      return;
    }
    closeDialog();
    await runUpload(false);
  }, [closeDialog, dirty, ns, runUpload, t]);

  /** Fetch remote info, then open the download confirmation. */
  const requestDownload = useCallback(async () => {
    if (dirty) {
      toast.error(t(`${ns}.unsavedChanges`));
      return;
    }
    setActionState("fetching_remote");
    try {
      const info = await api.fetchRemoteInfo();
      if ("empty" in info) {
        toast.info(t(`${ns}.noRemoteData`));
        return;
      }
      if (!info.compatible) {
        toast.error(
          t(`${ns}.incompatibleVersion`, adapter.incompatibleParams(info, t)),
        );
        return;
      }
      setRemoteInfo(info);
      setDialog("download");
    } catch (error) {
      toast.error(
        t(`${ns}.downloadFailed`, { error: backendErrorText(error, t) }),
      );
    } finally {
      setActionState("idle");
    }
  }, [adapter, api, dirty, ns, t]);

  const runDownload = useCallback(async () => {
    setActionState("downloading");
    try {
      await api.download();
      toast.success(t(`${ns}.downloadSuccess`));
      await invalidateAfterDataReplace(queryClient);
    } catch (error) {
      const reason = syncReinitReason(error);
      if (reason) {
        onReinit(kind, reason);
        return;
      }
      if (isSyncConflictError(error)) {
        // Rollback/replay detected (CCS-403): never applied silently.
        onConflict(kind, stripSyncConflictMarker(extractErrorMessage(error)));
        return;
      }
      toast.error(
        t(`${ns}.downloadFailed`, { error: backendErrorText(error, t) }),
      );
    } finally {
      setActionState("idle");
    }
  }, [api, kind, ns, onConflict, onReinit, queryClient, t]);

  const confirmDownload = useCallback(async () => {
    if (dirty) {
      toast.error(t(`${ns}.unsavedChanges`));
      return;
    }
    closeDialog();
    await runDownload();
  }, [closeDialog, dirty, ns, runDownload, t]);

  return {
    kind,
    ns,
    detailedRemoteInfo: adapter.detailedRemoteInfo,
    form,
    presetId,
    setPresetId,
    selectPreset,
    updateField,
    patchForm,
    setAutoSync,
    actionState,
    isBusy: actionState !== "idle",
    dirty,
    justSaved,
    hasSavedConfig: adapter.hasSavedConfig(config),
    remotePath: adapter.remotePath(form),
    dialog,
    remoteInfo,
    closeDialog,
    test,
    save,
    encryptionPrompt,
    closeEncryptionPrompt: () => setEncryptionPrompt(false),
    saveWithPassphrase,
    saveWithoutEncryption,
    requestUpload,
    confirmUpload,
    runUpload,
    requestDownload,
    confirmDownload,
    runDownload,
  };
}

export type SyncBackendState<K extends SyncKind = SyncKind> = ReturnType<
  typeof useSyncBackend<K>
>;
