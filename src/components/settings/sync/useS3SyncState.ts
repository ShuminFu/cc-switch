import { useCallback, useEffect, useState } from "react";
import { settingsApi } from "@/lib/api";
import type { S3SyncSettings } from "@/types";
import { detectS3Preset, S3_PRESETS } from "./syncPresets";
import { useSyncBackend, type SyncBackendApi } from "./useSyncBackend";
import { formatDateTime } from "@/lib/locale";

const S3_API: SyncBackendApi<S3SyncSettings> = {
  testConnection: (settings, preserveEmptySecret) =>
    settingsApi.s3TestConnection(settings, preserveEmptySecret),
  saveSettings: (settings, secretTouched) =>
    settingsApi.s3SyncSaveSettings(settings, secretTouched),
  fetchRemoteInfo: () => settingsApi.s3SyncFetchRemoteInfo(),
  upload: (options) => settingsApi.s3SyncUpload(options),
  download: (fingerprint) => settingsApi.s3SyncDownload(fingerprint),
};

export interface S3FormValues {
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

type S3TextField = Exclude<keyof S3FormValues, "autoSync" | "enabled">;
type S3ToggleField = "autoSync" | "enabled";

function formFromConfig(s3Config?: S3SyncSettings): S3FormValues {
  return {
    region: s3Config?.region ?? "",
    bucket: s3Config?.bucket ?? "",
    accessKeyId: s3Config?.accessKeyId ?? "",
    secretAccessKey: s3Config?.secretAccessKey ?? "",
    endpoint: s3Config?.endpoint ?? "",
    remoteRoot: s3Config?.remoteRoot ?? "cc-switch-sync",
    profile: s3Config?.profile ?? "default",
    autoSync: s3Config?.autoSync ?? false,
    enabled: s3Config?.enabled ?? false,
  };
}

/** S3 form state on top of the shared sync-backend state machine. */
export function useS3SyncState({ s3Config }: { s3Config?: S3SyncSettings }) {
  const [form, setForm] = useState<S3FormValues>(() =>
    formFromConfig(s3Config),
  );
  const [presetId, setPresetId] = useState(() =>
    detectS3Preset(s3Config?.endpoint),
  );
  const [secretTouched, setSecretTouched] = useState(false);
  const activePreset = S3_PRESETS.find((p) => p.id === presetId);

  const buildSettings = useCallback((): S3SyncSettings | null => {
    const bucket = form.bucket.trim();
    if (!bucket) return null;
    return {
      enabled: form.enabled,
      autoSync: form.autoSync,
      region: form.region.trim(),
      bucket,
      accessKeyId: form.accessKeyId.trim(),
      secretAccessKey: form.secretAccessKey,
      endpoint: form.endpoint.trim() || undefined,
      remoteRoot: form.remoteRoot.trim() || "cc-switch-sync",
      profile: form.profile.trim() || "default",
    };
  }, [form]);

  const backend = useSyncBackend<S3SyncSettings>({
    prefix: "settings.s3Sync",
    api: S3_API,
    buildSettings,
    missingFieldKey: "settings.s3Sync.missingBucket",
    secretTouched,
    incompatibleParams: (info) => ({ version: info.version }),
    onSaveSucceeded: () => setSecretTouched(false),
  });
  const { dirty, markDirty } = backend;

  // Sync S3 form when s3Config is loaded/updated from backend
  useEffect(() => {
    if (!s3Config || dirty) return;
    setForm(formFromConfig(s3Config));
    setPresetId(detectS3Preset(s3Config.endpoint));
    setSecretTouched(false);
  }, [s3Config, dirty]);

  const updateField = useCallback(
    (field: S3TextField, value: string) => {
      setForm((prev) => ({ ...prev, [field]: value }));
      if (field === "secretAccessKey") {
        setSecretTouched(true);
      }
      markDirty();
    },
    [markDirty],
  );

  const updateToggle = useCallback(
    (field: S3ToggleField, checked: boolean) => {
      setForm((prev) => ({ ...prev, [field]: checked }));
      markDirty();
    },
    [markDirty],
  );

  const handlePresetChange = useCallback(
    (id: string) => {
      setPresetId(id);
      markDirty();
    },
    [markDirty],
  );

  /** Reflect a backend-side disable (mutual exclusion with WebDAV). */
  const markDisabled = useCallback(() => {
    setForm((prev) => ({ ...prev, enabled: false, autoSync: false }));
  }, []);

  const lastSyncAt = s3Config?.status?.lastSyncAt;
  const lastError = s3Config?.status?.lastError?.trim();

  return {
    backend,
    form,
    presetId,
    activePreset,
    updateField,
    updateToggle,
    handlePresetChange,
    markDisabled,
    hasSavedConfig: Boolean(
      s3Config?.bucket?.trim() && s3Config?.accessKeyId?.trim(),
    ),
    lastSyncDisplay: lastSyncAt ? formatDateTime(lastSyncAt * 1000) : null,
    lastError,
    showAutoSyncError:
      !!lastError && s3Config?.status?.lastErrorSource === "auto",
    /** FIX-24: the last upload was refused because the remote changed. */
    showConflict: s3Config?.status?.lastErrorSource === "conflict",
    remotePath: `${form.bucket.trim() || "bucket"}/${form.remoteRoot.trim() || "cc-switch-sync"}/v2/db-v6/${form.profile.trim() || "default"}`,
  };
}

export type S3SyncState = ReturnType<typeof useS3SyncState>;
