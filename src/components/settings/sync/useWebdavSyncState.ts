import { useCallback, useEffect, useRef, useState } from "react";
import { settingsApi } from "@/lib/api";
import type { SettingsFormState } from "@/hooks/useSettings";
import type { WebDavSyncSettings } from "@/types";
import { detectWebdavPreset, WEBDAV_PRESETS } from "./syncPresets";
import { formatDbCompatVersion } from "./syncShared";
import { useSyncBackend, type SyncBackendApi } from "./useSyncBackend";
import { formatDateTime } from "@/lib/locale";

const WEBDAV_API: SyncBackendApi<WebDavSyncSettings> = {
  testConnection: (settings, preserveEmptyPassword) =>
    settingsApi.webdavTestConnection(settings, preserveEmptyPassword),
  saveSettings: (settings, passwordTouched) =>
    settingsApi.webdavSyncSaveSettings(settings, passwordTouched),
  fetchRemoteInfo: () => settingsApi.webdavSyncFetchRemoteInfo(),
  upload: (options) => settingsApi.webdavSyncUpload(options),
  download: (fingerprint) => settingsApi.webdavSyncDownload(fingerprint),
};

export interface WebdavFormValues {
  baseUrl: string;
  username: string;
  password: string;
  remoteRoot: string;
  profile: string;
  autoSync: boolean;
}

type WebdavTextField = Exclude<keyof WebdavFormValues, "autoSync">;

function buildPasswordPreservationKey(values: {
  baseUrl?: string | null;
  username?: string | null;
  remoteRoot?: string | null;
  profile?: string | null;
}) {
  return JSON.stringify({
    baseUrl: values.baseUrl ?? "",
    username: values.username ?? "",
    remoteRoot: values.remoteRoot ?? "cc-switch-sync",
    profile: values.profile ?? "default",
  });
}

interface UseWebdavSyncStateOptions {
  config?: WebDavSyncSettings;
  settings?: SettingsFormState;
  onAutoSave?: (updates: Partial<SettingsFormState>) => Promise<unknown>;
}

/** WebDAV form state on top of the shared sync-backend state machine. */
export function useWebdavSyncState({
  config,
  settings,
  onAutoSave,
}: UseWebdavSyncStateOptions) {
  const [passwordTouched, setPasswordTouched] = useState(false);
  const pendingPasswordPreservationRef = useRef<{
    key: string;
    password: string;
  } | null>(null);

  // Local form state — credentials are only persisted on explicit "Save".
  const [form, setForm] = useState<WebdavFormValues>(() => ({
    baseUrl: config?.baseUrl ?? "",
    username: config?.username ?? "",
    password: config?.password ?? "",
    remoteRoot: config?.remoteRoot ?? "cc-switch-sync",
    profile: config?.profile ?? "default",
    autoSync: config?.autoSync ?? false,
  }));

  // Preset selector — derived from initial URL, updated on user selection
  const [presetId, setPresetId] = useState(() =>
    detectWebdavPreset(config?.baseUrl ?? ""),
  );
  const activePreset = WEBDAV_PRESETS.find((p) => p.id === presetId);

  const [showAutoSyncConfirm, setShowAutoSyncConfirm] = useState(false);

  const buildSettings = useCallback((): WebDavSyncSettings | null => {
    const baseUrl = form.baseUrl.trim();
    if (!baseUrl) return null;
    return {
      enabled: true,
      baseUrl,
      username: form.username.trim(),
      // 未重新触碰密码时，提交空值让后端沿用已保存密码，表单里的值仅用于 UI 显示
      password: passwordTouched ? form.password : "",
      remoteRoot: form.remoteRoot.trim() || "cc-switch-sync",
      profile: form.profile.trim() || "default",
      autoSync: form.autoSync,
    };
  }, [form, passwordTouched]);

  const backend = useSyncBackend<WebDavSyncSettings>({
    prefix: "settings.webdavSync",
    api: WEBDAV_API,
    buildSettings,
    missingFieldKey: "settings.webdavSync.missingUrl",
    secretTouched: passwordTouched,
    incompatibleParams: (info, t) => ({
      protocolVersion: info.protocolVersion,
      dbCompatVersion:
        formatDbCompatVersion(info.dbCompatVersion) ?? t("common.unknown"),
    }),
    onBeforeSave: (submitted) => {
      pendingPasswordPreservationRef.current = form.password
        ? {
            key: buildPasswordPreservationKey(submitted),
            password: form.password,
          }
        : null;
    },
    onSaveSucceeded: () => setPasswordTouched(false),
    onSaveFailed: () => {
      pendingPasswordPreservationRef.current = null;
    },
  });
  const { dirty, markDirty } = backend;

  // Sync form when config is loaded/updated from backend, but not while user is editing
  useEffect(() => {
    if (!config || dirty) return;
    setForm(() => {
      const nextBaseUrl = config.baseUrl ?? "";
      const nextUsername = config.username ?? "";
      const nextRemoteRoot = config.remoteRoot ?? "cc-switch-sync";
      const nextProfile = config.profile ?? "default";
      const nextKey = buildPasswordPreservationKey({
        baseUrl: nextBaseUrl,
        username: nextUsername,
        remoteRoot: nextRemoteRoot,
        profile: nextProfile,
      });
      const pending = pendingPasswordPreservationRef.current;
      const shouldPreserveRedactedPassword =
        !config.password && pending?.key === nextKey && !!pending.password;

      const nextPassword =
        shouldPreserveRedactedPassword && pending
          ? pending.password
          : (config.password ?? "");

      pendingPasswordPreservationRef.current = null;

      return {
        baseUrl: nextBaseUrl,
        username: nextUsername,
        password: nextPassword,
        remoteRoot: nextRemoteRoot,
        profile: nextProfile,
        autoSync: config.autoSync ?? false,
      };
    });
    setPasswordTouched(false);
    setPresetId(detectWebdavPreset(config.baseUrl ?? ""));
  }, [config, dirty]);

  const updateField = useCallback(
    (field: WebdavTextField, value: string) => {
      setForm((prev) => ({ ...prev, [field]: value }));
      if (field === "password") {
        setPasswordTouched(true);
      }
      markDirty();
    },
    [markDirty],
  );

  const handlePresetChange = useCallback(
    (id: string) => {
      setPresetId(id);
      const preset = WEBDAV_PRESETS.find((p) => p.id === id);
      if (preset?.baseUrl) {
        setForm((prev) => ({ ...prev, baseUrl: preset.baseUrl }));
        markDirty();
      }
    },
    [markDirty],
  );

  // When user edits the URL, check if it still matches the current preset on blur
  const handleBaseUrlBlur = useCallback(() => {
    if (presetId === "custom") return;
    const detected = detectWebdavPreset(form.baseUrl);
    if (detected !== presetId) {
      setPresetId("custom");
    }
  }, [form.baseUrl, presetId]);

  const handleAutoSyncChange = useCallback(
    (checked: boolean) => {
      if (checked && !settings?.autoSyncConfirmed) {
        setShowAutoSyncConfirm(true);
        return;
      }
      setForm((prev) => ({ ...prev, autoSync: checked }));
      markDirty();
    },
    [markDirty, settings?.autoSyncConfirmed],
  );

  const handleAutoSyncConfirm = useCallback(async () => {
    setShowAutoSyncConfirm(false);
    await onAutoSave?.({ autoSyncConfirmed: true });
    setForm((prev) => ({ ...prev, autoSync: true }));
    markDirty();
  }, [markDirty, onAutoSave]);

  const cancelAutoSyncConfirm = useCallback(
    () => setShowAutoSyncConfirm(false),
    [],
  );

  const lastSyncAt = config?.status?.lastSyncAt;
  const lastError = config?.status?.lastError?.trim();

  return {
    backend,
    form,
    presetId,
    activePreset,
    updateField,
    handlePresetChange,
    handleBaseUrlBlur,
    handleAutoSyncChange,
    showAutoSyncConfirm,
    handleAutoSyncConfirm,
    cancelAutoSyncConfirm,
    hasSavedConfig: Boolean(
      config?.baseUrl?.trim() && config?.username?.trim(),
    ),
    lastSyncDisplay: lastSyncAt ? formatDateTime(lastSyncAt * 1000) : null,
    lastError,
    showAutoSyncError:
      !!lastError && config?.status?.lastErrorSource === "auto",
    /** FIX-24: the last upload was refused because the remote changed. */
    showConflict: config?.status?.lastErrorSource === "conflict",
    remotePath: `/${form.remoteRoot.trim() || "cc-switch-sync"}/v2/db-v6/${form.profile.trim() || "default"}`,
  };
}

export type WebdavSyncState = ReturnType<typeof useWebdavSyncState>;
