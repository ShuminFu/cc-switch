import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import { initialSyncFlowState, syncFlowReducer } from "./sync/syncFlowReducer";
import { SyncActions } from "./sync/SyncActions";
import { WebdavFields } from "./sync/WebdavFields";
import {
  S3Fields,
  type S3TextField,
  type S3ToggleField,
} from "./sync/S3Fields";
import { SyncUploadDialog } from "./sync/SyncUploadDialog";
import { SyncDownloadDialog } from "./sync/SyncDownloadDialog";
import { formatDbCompatVersion } from "./sync/format";
import { AlertTriangle } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { settingsApi } from "@/lib/api";
import { openSyncConflict } from "@/lib/syncConflict";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { SettingsFormState } from "@/hooks/useSettings";
import type { S3SyncSettings, WebDavSyncSettings } from "@/types";
import { WEBDAV_PRESETS, detectPreset } from "@/config/syncPresets";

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

// ─── Types ──────────────────────────────────────────────────

type SyncType = "webdav" | "s3";

interface WebdavSyncSectionProps {
  config?: WebDavSyncSettings;
  s3Config?: S3SyncSettings;
  settings?: SettingsFormState;
  onAutoSave?: (updates: Partial<SettingsFormState>) => Promise<unknown>;
}

// ─── Main component ─────────────────────────────────────────

export function WebdavSyncSection({
  config,
  s3Config,
  settings,
  onAutoSave,
}: WebdavSyncSectionProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [flow, dispatchFlow] = useReducer(
    syncFlowReducer,
    initialSyncFlowState,
  );
  const actionState = flow.action;
  const [dirty, setDirty] = useState(false);
  const [passwordTouched, setPasswordTouched] = useState(false);
  const [justSaved, setJustSaved] = useState(false);
  const justSavedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingPasswordPreservationRef = useRef<{
    key: string;
    password: string;
  } | null>(null);

  // ─── Sync type selector ────────────────────────────────────
  const [syncType, setSyncType] = useState<SyncType>(() =>
    s3Config?.enabled ? "s3" : "webdav",
  );
  const [pendingSyncType, setPendingSyncType] = useState<SyncType | null>(null);

  // Sync the selector when settings load asynchronously
  useEffect(() => {
    if (s3Config?.enabled) {
      setSyncType("s3");
    }
  }, [s3Config?.enabled]);

  // Local form state — credentials are only persisted on explicit "Save".
  const [form, setForm] = useState(() => ({
    baseUrl: config?.baseUrl ?? "",
    username: config?.username ?? "",
    password: config?.password ?? "",
    remoteRoot: config?.remoteRoot ?? "cc-switch-sync",
    profile: config?.profile ?? "default",
    autoSync: config?.autoSync ?? false,
  }));

  // ─── S3 form state ─────────────────────────────────────────
  const [s3Preset, setS3Preset] = useState("aws-s3");
  const [s3Region, setS3Region] = useState(s3Config?.region ?? "");
  const [s3Bucket, setS3Bucket] = useState(s3Config?.bucket ?? "");
  const [s3AccessKeyId, setS3AccessKeyId] = useState(
    s3Config?.accessKeyId ?? "",
  );
  const [s3SecretAccessKey, setS3SecretAccessKey] = useState(
    s3Config?.secretAccessKey ?? "",
  );
  const [s3Endpoint, setS3Endpoint] = useState(s3Config?.endpoint ?? "");
  const [s3RemoteRoot, setS3RemoteRoot] = useState(
    s3Config?.remoteRoot ?? "cc-switch-sync",
  );
  const [s3Profile, setS3Profile] = useState(s3Config?.profile ?? "default");
  const [s3AutoSync, setS3AutoSync] = useState(s3Config?.autoSync ?? false);
  const [s3Enabled, setS3Enabled] = useState(s3Config?.enabled ?? false);
  const [s3SecretTouched, setS3SecretTouched] = useState(false);
  const [s3Dirty, setS3Dirty] = useState(false);
  const [s3JustSaved, setS3JustSaved] = useState(false);
  const s3JustSavedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(
    null,
  );
  const [s3Flow, dispatchS3Flow] = useReducer(
    syncFlowReducer,
    initialSyncFlowState,
  );
  const s3ActionState = s3Flow.action;
  const s3DialogType = s3Flow.dialog;
  const s3RemoteInfo = s3Flow.remoteInfo;

  // Preset selector — derived from initial URL, updated on user selection
  const [presetId, setPresetId] = useState(() =>
    detectPreset(config?.baseUrl ?? ""),
  );

  // Confirmation dialog state
  const dialogType = flow.dialog;
  const remoteInfo = flow.remoteInfo;
  const [showAutoSyncConfirm, setShowAutoSyncConfirm] = useState(false);

  const closeDialog = useCallback(() => {
    dispatchFlow({ type: "closeDialog" });
  }, []);

  const closeS3Dialog = useCallback(() => {
    dispatchS3Flow({ type: "closeDialog" });
  }, []);

  // Cleanup justSaved timer on unmount
  useEffect(() => {
    return () => {
      if (justSavedTimerRef.current) clearTimeout(justSavedTimerRef.current);
      if (s3JustSavedTimerRef.current)
        clearTimeout(s3JustSavedTimerRef.current);
    };
  }, []);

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
      const shouldPreserveRedactedPassword =
        !config.password &&
        pendingPasswordPreservationRef.current?.key === nextKey &&
        !!pendingPasswordPreservationRef.current.password;

      const nextPassword = shouldPreserveRedactedPassword
        ? pendingPasswordPreservationRef.current!.password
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
    setPresetId(detectPreset(config.baseUrl ?? ""));
  }, [config, dirty]);

  // Sync S3 form when s3Config is loaded/updated from backend
  useEffect(() => {
    if (!s3Config || s3Dirty) return;
    setS3Region(s3Config.region ?? "");
    setS3Bucket(s3Config.bucket ?? "");
    setS3AccessKeyId(s3Config.accessKeyId ?? "");
    setS3SecretAccessKey(s3Config.secretAccessKey ?? "");
    setS3Endpoint(s3Config.endpoint ?? "");
    setS3RemoteRoot(s3Config.remoteRoot ?? "cc-switch-sync");
    setS3Profile(s3Config.profile ?? "default");
    setS3AutoSync(s3Config.autoSync ?? false);
    setS3Enabled(s3Config.enabled ?? false);
    setS3SecretTouched(false);
  }, [s3Config, s3Dirty]);

  const updateField = useCallback((field: keyof typeof form, value: string) => {
    setForm((prev) => ({ ...prev, [field]: value }));
    if (field === "password") {
      setPasswordTouched(true);
    }
    setDirty(true);
    setJustSaved(false);
    if (justSavedTimerRef.current) {
      clearTimeout(justSavedTimerRef.current);
      justSavedTimerRef.current = null;
    }
  }, []);

  const handlePresetChange = useCallback((id: string) => {
    setPresetId(id);
    const preset = WEBDAV_PRESETS.find((p) => p.id === id);
    if (preset?.baseUrl) {
      setForm((prev) => ({ ...prev, baseUrl: preset.baseUrl }));
      setDirty(true);
      setJustSaved(false);
      if (justSavedTimerRef.current) {
        clearTimeout(justSavedTimerRef.current);
        justSavedTimerRef.current = null;
      }
    }
  }, []);

  // When user edits the URL, check if it still matches the current preset on blur
  const handleBaseUrlBlur = useCallback(() => {
    if (presetId === "custom") return;
    const detected = detectPreset(form.baseUrl);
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
      setDirty(true);
      setJustSaved(false);
      if (justSavedTimerRef.current) {
        clearTimeout(justSavedTimerRef.current);
        justSavedTimerRef.current = null;
      }
    },
    [settings?.autoSyncConfirmed],
  );

  const handleAutoSyncConfirm = useCallback(async () => {
    setShowAutoSyncConfirm(false);
    await onAutoSave?.({ autoSyncConfirmed: true });
    setForm((prev) => ({ ...prev, autoSync: true }));
    setDirty(true);
    setJustSaved(false);
    if (justSavedTimerRef.current) {
      clearTimeout(justSavedTimerRef.current);
      justSavedTimerRef.current = null;
    }
  }, [onAutoSave]);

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

  // ─── Handlers ───────────────────────────────────────────

  const handleTest = useCallback(async () => {
    const settings = buildSettings();
    if (!settings) {
      toast.error(t("settings.webdavSync.missingUrl"));
      return;
    }
    dispatchFlow({ type: "start", action: "testing" });
    try {
      await settingsApi.webdavTestConnection(settings, !passwordTouched);
      toast.success(t("settings.webdavSync.testSuccess"));
    } catch (error) {
      toast.error(
        t("settings.webdavSync.testFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      dispatchFlow({ type: "finish" });
    }
  }, [buildSettings, passwordTouched, t]);

  const handleSave = useCallback(async () => {
    const settings = buildSettings();
    if (!settings) {
      toast.error(t("settings.webdavSync.missingUrl"));
      return;
    }
    dispatchFlow({ type: "start", action: "saving" });
    pendingPasswordPreservationRef.current = form.password
      ? {
          key: buildPasswordPreservationKey(settings),
          password: form.password,
        }
      : null;
    try {
      await settingsApi.webdavSyncSaveSettings(settings, passwordTouched);
      setDirty(false);
      setPasswordTouched(false);
      // Show "saved" indicator for 2 seconds
      setJustSaved(true);
      if (justSavedTimerRef.current) clearTimeout(justSavedTimerRef.current);
      justSavedTimerRef.current = setTimeout(() => {
        setJustSaved(false);
        justSavedTimerRef.current = null;
      }, 2000);
      await queryClient.invalidateQueries();
    } catch (error) {
      pendingPasswordPreservationRef.current = null;
      toast.error(
        t("settings.webdavSync.saveFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
      dispatchFlow({ type: "finish" });
      return;
    }

    // Auto-test connection after save
    dispatchFlow({ type: "start", action: "testing" });
    try {
      await settingsApi.webdavTestConnection(settings, true);
      toast.success(t("settings.webdavSync.saveAndTestSuccess"));
    } catch (error) {
      toast.warning(
        t("settings.webdavSync.saveAndTestFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      dispatchFlow({ type: "finish" });
    }
  }, [buildSettings, form.password, passwordTouched, queryClient, t]);

  /** Fetch remote info, then open upload confirmation dialog. */
  const handleUploadClick = useCallback(async () => {
    if (dirty) {
      toast.error(t("settings.webdavSync.unsavedChanges"));
      return;
    }
    dispatchFlow({ type: "start", action: "fetching_remote" });
    try {
      // 远端被其他设备更新过：改为展示冲突对比（SYNC-F1）。检查失败不阻止上传
      const conflict = await settingsApi
        .syncCheckConflict("webdav")
        .catch(() => null);
      if (conflict?.conflict) {
        openSyncConflict({ transport: "webdav", info: conflict });
        dispatchFlow({ type: "finish" });
        return;
      }
      const info = await settingsApi.webdavSyncFetchRemoteInfo();
      dispatchFlow({
        type: "openDialog",
        dialog: "upload",
        remoteInfo: "empty" in info ? null : info,
      });
    } catch {
      dispatchFlow({ type: "closeDialog" });
      toast.error(t("settings.webdavSync.fetchRemoteFailed"));
      dispatchFlow({ type: "finish" });
      return;
    }
    dispatchFlow({ type: "finish" });
  }, [dirty, t]);

  /** Actually perform the upload after user confirms. */
  const handleUploadConfirm = useCallback(async () => {
    if (dirty) {
      toast.error(t("settings.webdavSync.unsavedChanges"));
      return;
    }
    dispatchFlow({ type: "confirm", action: "uploading" });
    try {
      await settingsApi.webdavSyncUpload();
      toast.success(t("settings.webdavSync.uploadSuccess"));
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("settings.webdavSync.uploadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      dispatchFlow({ type: "finish" });
    }
  }, [dirty, queryClient, t]);

  /** Fetch remote info, then open download confirmation dialog. */
  const handleDownloadClick = useCallback(async () => {
    if (dirty) {
      toast.error(t("settings.webdavSync.unsavedChanges"));
      return;
    }
    dispatchFlow({ type: "start", action: "fetching_remote" });
    try {
      const info = await settingsApi.webdavSyncFetchRemoteInfo();
      if ("empty" in info) {
        toast.info(t("settings.webdavSync.noRemoteData"));
        return;
      }
      if (!info.compatible) {
        toast.error(
          t("settings.webdavSync.incompatibleVersion", {
            protocolVersion: info.protocolVersion,
            dbCompatVersion:
              formatDbCompatVersion(info.dbCompatVersion) ??
              t("common.unknown"),
          }),
        );
        return;
      }
      dispatchFlow({
        type: "openDialog",
        dialog: "download",
        remoteInfo: info,
      });
    } catch (error) {
      toast.error(
        t("settings.webdavSync.downloadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      dispatchFlow({ type: "finish" });
    }
  }, [dirty, t]);

  /** Actually perform the download after user confirms. */
  const handleDownloadConfirm = useCallback(async () => {
    if (dirty) {
      toast.error(t("settings.webdavSync.unsavedChanges"));
      return;
    }
    dispatchFlow({ type: "confirm", action: "downloading" });
    try {
      await settingsApi.webdavSyncDownload();
      toast.success(t("settings.webdavSync.downloadSuccess"));
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("settings.webdavSync.downloadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      dispatchFlow({ type: "finish" });
    }
  }, [dirty, queryClient, t]);

  // ─── S3 helpers ────────────────────────────────────────────

  const markS3Dirty = useCallback(() => {
    setS3Dirty(true);
    setS3JustSaved(false);
    if (s3JustSavedTimerRef.current) {
      clearTimeout(s3JustSavedTimerRef.current);
      s3JustSavedTimerRef.current = null;
    }
  }, []);

  const handleS3PresetChange = useCallback(
    (id: string) => {
      setS3Preset(id);
      markS3Dirty();
    },
    [markS3Dirty],
  );

  const updateS3Field = useCallback(
    (field: S3TextField, value: string) => {
      const setters: Record<S3TextField, (v: string) => void> = {
        region: setS3Region,
        bucket: setS3Bucket,
        accessKeyId: setS3AccessKeyId,
        secretAccessKey: setS3SecretAccessKey,
        endpoint: setS3Endpoint,
        remoteRoot: setS3RemoteRoot,
        profile: setS3Profile,
      };
      setters[field](value);
      if (field === "secretAccessKey") setS3SecretTouched(true);
      markS3Dirty();
    },
    [markS3Dirty],
  );

  const updateS3Toggle = useCallback(
    (field: S3ToggleField, checked: boolean) => {
      if (field === "autoSync") setS3AutoSync(checked);
      else setS3Enabled(checked);
      markS3Dirty();
    },
    [markS3Dirty],
  );

  const buildS3Settings = useCallback((): S3SyncSettings => {
    return {
      enabled: s3Enabled,
      autoSync: s3AutoSync,
      region: s3Region.trim(),
      bucket: s3Bucket.trim(),
      accessKeyId: s3AccessKeyId.trim(),
      secretAccessKey: s3SecretAccessKey,
      endpoint: s3Endpoint.trim() || undefined,
      remoteRoot: s3RemoteRoot.trim() || "cc-switch-sync",
      profile: s3Profile.trim() || "default",
    };
  }, [
    s3Enabled,
    s3AutoSync,
    s3Region,
    s3Bucket,
    s3AccessKeyId,
    s3SecretAccessKey,
    s3Endpoint,
    s3RemoteRoot,
    s3Profile,
  ]);

  // ─── S3 Handlers ──────────────────────────────────────────

  const handleS3Test = useCallback(async () => {
    const s3Settings = buildS3Settings();
    if (!s3Settings.bucket) {
      toast.error(t("settings.s3Sync.missingBucket"));
      return;
    }
    dispatchS3Flow({ type: "start", action: "testing" });
    try {
      await settingsApi.s3TestConnection(s3Settings, !s3SecretTouched);
      toast.success(t("settings.s3Sync.testSuccess"));
    } catch (error) {
      toast.error(
        t("settings.s3Sync.testFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      dispatchS3Flow({ type: "finish" });
    }
  }, [buildS3Settings, s3SecretTouched, t]);

  const handleS3Save = useCallback(async () => {
    const s3Settings = buildS3Settings();
    if (!s3Settings.bucket) {
      toast.error(t("settings.s3Sync.missingBucket"));
      return;
    }
    dispatchS3Flow({ type: "start", action: "saving" });
    try {
      await settingsApi.s3SyncSaveSettings(s3Settings, s3SecretTouched);
      setS3Dirty(false);
      setS3SecretTouched(false);
      setS3JustSaved(true);
      if (s3JustSavedTimerRef.current)
        clearTimeout(s3JustSavedTimerRef.current);
      s3JustSavedTimerRef.current = setTimeout(() => {
        setS3JustSaved(false);
        s3JustSavedTimerRef.current = null;
      }, 2000);
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("settings.s3Sync.saveFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
      dispatchS3Flow({ type: "finish" });
      return;
    }

    // Auto-test connection after save
    dispatchS3Flow({ type: "start", action: "testing" });
    try {
      await settingsApi.s3TestConnection(s3Settings, true);
      toast.success(t("settings.s3Sync.saveAndTestSuccess"));
    } catch (error) {
      toast.warning(
        t("settings.s3Sync.saveAndTestFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      dispatchS3Flow({ type: "finish" });
    }
  }, [buildS3Settings, s3SecretTouched, queryClient, t]);

  const handleS3UploadClick = useCallback(async () => {
    if (s3Dirty) {
      toast.error(t("settings.s3Sync.unsavedChanges"));
      return;
    }
    dispatchS3Flow({ type: "start", action: "fetching_remote" });
    try {
      // 远端被其他设备更新过：改为展示冲突对比（SYNC-F1）。检查失败不阻止上传
      const conflict = await settingsApi
        .syncCheckConflict("s3")
        .catch(() => null);
      if (conflict?.conflict) {
        openSyncConflict({ transport: "s3", info: conflict });
        dispatchS3Flow({ type: "finish" });
        return;
      }
      const info = await settingsApi.s3SyncFetchRemoteInfo();
      dispatchS3Flow({
        type: "openDialog",
        dialog: "upload",
        remoteInfo: "empty" in info ? null : info,
      });
    } catch {
      dispatchS3Flow({ type: "closeDialog" });
      toast.error(t("settings.s3Sync.fetchRemoteFailed"));
      dispatchS3Flow({ type: "finish" });
      return;
    }
    dispatchS3Flow({ type: "finish" });
  }, [s3Dirty, t]);

  const handleS3UploadConfirm = useCallback(async () => {
    if (s3Dirty) {
      toast.error(t("settings.s3Sync.unsavedChanges"));
      return;
    }
    dispatchS3Flow({ type: "confirm", action: "uploading" });
    try {
      await settingsApi.s3SyncUpload();
      toast.success(t("settings.s3Sync.uploadSuccess"));
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("settings.s3Sync.uploadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      dispatchS3Flow({ type: "finish" });
    }
  }, [s3Dirty, queryClient, t]);

  const handleS3DownloadClick = useCallback(async () => {
    if (s3Dirty) {
      toast.error(t("settings.s3Sync.unsavedChanges"));
      return;
    }
    dispatchS3Flow({ type: "start", action: "fetching_remote" });
    try {
      const info = await settingsApi.s3SyncFetchRemoteInfo();
      if ("empty" in info) {
        toast.info(t("settings.s3Sync.noRemoteData"));
        return;
      }
      if (!info.compatible) {
        toast.error(
          t("settings.s3Sync.incompatibleVersion", {
            version: info.version,
          }),
        );
        return;
      }
      dispatchS3Flow({
        type: "openDialog",
        dialog: "download",
        remoteInfo: info,
      });
    } catch (error) {
      toast.error(
        t("settings.s3Sync.downloadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      dispatchS3Flow({ type: "finish" });
    }
  }, [s3Dirty, t]);

  const handleS3DownloadConfirm = useCallback(async () => {
    if (s3Dirty) {
      toast.error(t("settings.s3Sync.unsavedChanges"));
      return;
    }
    dispatchS3Flow({ type: "confirm", action: "downloading" });
    try {
      await settingsApi.s3SyncDownload();
      toast.success(t("settings.s3Sync.downloadSuccess"));
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(
        t("settings.s3Sync.downloadFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    } finally {
      dispatchS3Flow({ type: "finish" });
    }
  }, [s3Dirty, queryClient, t]);

  // ─── Sync type switching with mutual exclusion ─────────────

  const handleSyncTypeChange = useCallback(
    (value: string) => {
      const next = value as SyncType;
      if (next === syncType) return;

      // Check if the "other" type is currently enabled
      const otherEnabled =
        next === "s3"
          ? config?.enabled !== false && Boolean(config?.baseUrl?.trim())
          : s3Config?.enabled === true;

      if (otherEnabled) {
        setPendingSyncType(next);
        dispatchFlow({ type: "openDialog", dialog: "mutual_exclusion" });
      } else {
        setSyncType(next);
      }
    },
    [syncType, config, s3Config],
  );

  const handleMutualExclusionConfirm = useCallback(async () => {
    if (!pendingSyncType) return;
    closeDialog();
    try {
      if (pendingSyncType === "s3") {
        // Disable WebDAV
        const disabledWebdav: WebDavSyncSettings = {
          ...config,
          enabled: false,
          autoSync: false,
        };
        await settingsApi.webdavSyncSaveSettings(disabledWebdav, false);
      } else {
        // Disable S3
        const disabledS3: S3SyncSettings = {
          ...s3Config,
          enabled: false,
          autoSync: false,
        };
        await settingsApi.s3SyncSaveSettings(disabledS3, false);
        setS3Enabled(false);
        setS3AutoSync(false);
      }
      await queryClient.invalidateQueries();
      setSyncType(pendingSyncType);
    } catch (error) {
      toast.error(
        t("settings.s3Sync.mutualExclusionFailed", {
          error: (error as Error)?.message ?? String(error),
        }),
      );
    }
    setPendingSyncType(null);
  }, [pendingSyncType, closeDialog, config, s3Config, queryClient, t]);

  const handleMutualExclusionCancel = useCallback(() => {
    closeDialog();
    setPendingSyncType(null);
  }, [closeDialog]);

  // ─── Derived state ──────────────────────────────────────

  const isLoading = actionState !== "idle";
  const isS3Loading = s3ActionState !== "idle";
  const hasSavedConfig = Boolean(
    config?.baseUrl?.trim() && config?.username?.trim(),
  );
  const hasS3SavedConfig = Boolean(
    s3Config?.bucket?.trim() && s3Config?.accessKeyId?.trim(),
  );

  const lastSyncAt = config?.status?.lastSyncAt;
  const lastSyncDisplay = lastSyncAt
    ? new Date(lastSyncAt * 1000).toLocaleString()
    : null;
  const lastError = config?.status?.lastError?.trim();
  const showAutoSyncError =
    !!lastError && config?.status?.lastErrorSource === "auto";
  const currentRemotePath = `/${form.remoteRoot.trim() || "cc-switch-sync"}/v2/db-v6/${form.profile.trim() || "default"}`;
  const currentS3RemotePath = `${s3Bucket.trim() || "bucket"}/${s3RemoteRoot.trim() || "cc-switch-sync"}/v2/db-v6/${s3Profile.trim() || "default"}`;
  const remoteDbCompatDisplay = formatDbCompatVersion(
    remoteInfo?.dbCompatVersion,
  );
  const remoteIsLegacy = remoteInfo?.layout === "legacy";

  const s3LastSyncAt = s3Config?.status?.lastSyncAt;
  const s3LastSyncDisplay = s3LastSyncAt
    ? new Date(s3LastSyncAt * 1000).toLocaleString()
    : null;
  const s3LastError = s3Config?.status?.lastError?.trim();
  const s3ShowAutoSyncError =
    !!s3LastError && s3Config?.status?.lastErrorSource === "auto";

  // ─── Render ─────────────────────────────────────────────

  return (
    <section className="space-y-4">
      <header className="space-y-2">
        <h3 className="text-base font-semibold text-foreground">
          {t("settings.webdavSync.title")}
        </h3>
        <p className="text-sm text-muted-foreground">
          {t("settings.webdavSync.description")}
        </p>
      </header>

      {/* ─── Sync type selector ───────────────────────────── */}
      <div className="flex items-center gap-4">
        <label className="w-40 text-xs font-medium text-foreground shrink-0">
          {t("settings.syncType.label")}
        </label>
        <Select
          value={syncType}
          onValueChange={handleSyncTypeChange}
          disabled={isLoading || isS3Loading}
        >
          <SelectTrigger className="text-xs flex-1">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="webdav">
              {t("settings.syncType.webdav")}
            </SelectItem>
            <SelectItem value="s3">{t("settings.syncType.s3")}</SelectItem>
          </SelectContent>
        </Select>
      </div>

      {/* ─── WebDAV form ──────────────────────────────────── */}
      {syncType === "webdav" && (
        <div className="space-y-4 rounded-lg border border-border bg-muted/40 p-6">
          <WebdavFields
            form={form}
            presetId={presetId}
            disabled={isLoading}
            onPresetChange={handlePresetChange}
            onFieldChange={updateField}
            onBaseUrlBlur={handleBaseUrlBlur}
            onAutoSyncChange={handleAutoSyncChange}
          />

          <SyncActions
            i18nPrefix="settings.webdavSync"
            lastSyncDisplay={lastSyncDisplay}
            showAutoSyncError={Boolean(showAutoSyncError)}
            lastError={lastError}
            actionState={actionState}
            dirty={dirty}
            justSaved={justSaved}
            hasSavedConfig={Boolean(hasSavedConfig)}
            onTest={handleTest}
            onSave={handleSave}
            onUpload={handleUploadClick}
            onDownload={handleDownloadClick}
          />
        </div>
      )}

      {/* ─── S3 form ──────────────────────────────────────── */}
      {syncType === "s3" && (
        <div className="space-y-4 rounded-lg border border-border bg-muted/40 p-6">
          <S3Fields
            values={{
              region: s3Region,
              bucket: s3Bucket,
              accessKeyId: s3AccessKeyId,
              secretAccessKey: s3SecretAccessKey,
              endpoint: s3Endpoint,
              remoteRoot: s3RemoteRoot,
              profile: s3Profile,
              autoSync: s3AutoSync,
              enabled: s3Enabled,
            }}
            presetId={s3Preset}
            disabled={isS3Loading}
            onPresetChange={handleS3PresetChange}
            onFieldChange={updateS3Field}
            onToggleChange={updateS3Toggle}
          />

          <SyncActions
            i18nPrefix="settings.s3Sync"
            lastSyncDisplay={s3LastSyncDisplay}
            showAutoSyncError={Boolean(s3ShowAutoSyncError)}
            lastError={s3LastError}
            actionState={s3ActionState}
            dirty={s3Dirty}
            justSaved={s3JustSaved}
            hasSavedConfig={Boolean(hasS3SavedConfig)}
            onTest={handleS3Test}
            onSave={handleS3Save}
            onUpload={handleS3UploadClick}
            onDownload={handleS3DownloadClick}
          />
        </div>
      )}

      {/* ─── WebDAV Upload confirmation dialog ───────────── */}
      <SyncUploadDialog
        i18nPrefix="settings.webdavSync"
        open={dialogType === "upload"}
        onClose={closeDialog}
        onConfirm={handleUploadConfirm}
        targetPath={currentRemotePath}
        remoteInfo={remoteInfo}
        remoteDetails={{ dbCompat: remoteDbCompatDisplay }}
        isLegacy={remoteIsLegacy}
      />

      {/* ─── WebDAV Download confirmation dialog ─────────── */}
      <SyncDownloadDialog
        i18nPrefix="settings.webdavSync"
        open={dialogType === "download"}
        onClose={closeDialog}
        onConfirm={handleDownloadConfirm}
        remoteInfo={remoteInfo}
        remoteDetails={{ dbCompat: remoteDbCompatDisplay }}
      />

      {/* ─── S3 Upload confirmation dialog ───────────────── */}
      <SyncUploadDialog
        i18nPrefix="settings.s3Sync"
        open={s3DialogType === "upload"}
        onClose={closeS3Dialog}
        onConfirm={handleS3UploadConfirm}
        targetPath={currentS3RemotePath}
        remoteInfo={s3RemoteInfo}
      />

      {/* ─── S3 Download confirmation dialog ─────────────── */}
      <SyncDownloadDialog
        i18nPrefix="settings.s3Sync"
        open={s3DialogType === "download"}
        onClose={closeS3Dialog}
        onConfirm={handleS3DownloadConfirm}
        remoteInfo={s3RemoteInfo}
      />

      {/* ─── Mutual exclusion confirmation dialog ────────── */}
      <Dialog
        open={dialogType === "mutual_exclusion"}
        onOpenChange={(open) => {
          if (!open) handleMutualExclusionCancel();
        }}
      >
        <DialogContent className="max-w-sm" zIndex="alert">
          <DialogHeader className="space-y-3 border-b-0 bg-transparent pb-0">
            <DialogTitle className="flex items-center gap-2 text-lg font-semibold">
              <AlertTriangle className="h-5 w-5 text-destructive" />
              {t("settings.s3Sync.mutualExclusionTitle")}
            </DialogTitle>
            <DialogDescription asChild>
              <div className="space-y-3 text-sm leading-relaxed">
                <p>{t("settings.s3Sync.mutualExclusionMessage")}</p>
              </div>
            </DialogDescription>
          </DialogHeader>
          <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
            <Button variant="outline" onClick={handleMutualExclusionCancel}>
              {t("common.cancel")}
            </Button>
            <Button
              variant="destructive"
              onClick={handleMutualExclusionConfirm}
            >
              {t("common.confirm")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* ─── Auto-sync confirmation dialog ────────────────── */}
      <ConfirmDialog
        isOpen={showAutoSyncConfirm}
        variant="info"
        title={t("confirm.autoSync.title")}
        message={t("confirm.autoSync.message")}
        confirmText={t("confirm.autoSync.confirm")}
        onConfirm={() => void handleAutoSyncConfirm()}
        onCancel={() => setShowAutoSyncConfirm(false)}
      />
    </section>
  );
}
