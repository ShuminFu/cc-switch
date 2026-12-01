import { useCallback, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { useQueryClient } from "@tanstack/react-query";
import { providersApi, settingsApi } from "@/lib/api";
import { syncCurrentProvidersLiveSafe } from "@/utils/postChangeSync";
import {
  usePatchSettingsMutation,
  useSettingsQuery,
  useSaveSettingsMutation,
} from "@/lib/query";
import type { SettingsPatch } from "@/lib/api/settings";
import type { Settings } from "@/types";
import { useSettingsForm, type SettingsFormState } from "./useSettingsForm";
import {
  DIRECTORY_KEY_TO_SETTINGS_FIELD,
  useDirectorySettings,
  type AppDirectoryKey,
  type DirectoryAppId,
  type DirectorySettingsField,
  type ResolvedDirectories,
} from "./useDirectorySettings";
import { useSettingsMetadata } from "./useSettingsMetadata";
import { queryKeys } from "@/lib/query/keys";

interface SaveResult {
  requiresRestart: boolean;
}

export interface UseSettingsResult {
  settings: SettingsFormState | null;
  isLoading: boolean;
  isSaving: boolean;
  isPortable: boolean;
  appConfigDir?: string;
  resolvedDirs: ResolvedDirectories;
  requiresRestart: boolean;
  updateSettings: (updates: Partial<SettingsFormState>) => void;
  updateDirectory: (app: DirectoryAppId, value?: string) => void;
  updateAppConfigDir: (value?: string) => void;
  browseDirectory: (app: DirectoryAppId) => Promise<void>;
  browseAppConfigDir: () => Promise<void>;
  resetDirectory: (app: DirectoryAppId) => Promise<void>;
  resetAppConfigDir: () => Promise<void>;
  saveSettings: (
    overrides?: Partial<SettingsFormState>,
    options?: { silent?: boolean },
  ) => Promise<SaveResult | null>;
  autoSaveSettings: (
    updates: Partial<SettingsFormState>,
  ) => Promise<SaveResult | null>;
  resetSettings: () => void;
  acknowledgeRestart: () => void;
}

export type { SettingsFormState, ResolvedDirectories };

const sanitizeDir = (value?: string | null): string | undefined => {
  if (!value) return undefined;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : undefined;
};

const DIRECTORY_FIELDS = Object.values(
  DIRECTORY_KEY_TO_SETTINGS_FIELD,
) as DirectorySettingsField[];

/** Every app directory of `settings`, trimmed; blank means unset. */
const sanitizedDirectories = (
  settings: Partial<Settings> | null | undefined,
): Record<DirectorySettingsField, string | undefined> =>
  Object.fromEntries(
    DIRECTORY_FIELDS.map((field) => [field, sanitizeDir(settings?.[field])]),
  ) as Record<DirectorySettingsField, string | undefined>;

/** Whether any app directory in `next` differs from `previous` (CCS-1027). */
const directoriesChanged = (
  previous: Partial<Settings> | null | undefined,
  next: Partial<Settings>,
): boolean =>
  DIRECTORY_FIELDS.some(
    (field) =>
      field in next &&
      sanitizeDir(next[field]) !== sanitizeDir(previous?.[field]),
  );

/** Settings keys `patch_settings` refuses (see PATCH_FORBIDDEN_KEYS). */
const FULL_SAVE_KEYS: ReadonlyArray<keyof Settings> = [
  "unifyCodexSessionHistory",
];

/**
 * The autosave patch (CCS-1028): only the changed keys, directories
 * sanitized and a blank one sent as `null` (unset).
 */
const toSettingsPatch = (
  updates: Partial<SettingsFormState>,
): SettingsPatch => {
  const {
    webdavSync: _ignoredWebdavSync,
    s3Sync: _ignoredS3Sync,
    ...rest
  } = updates;
  const patch: SettingsPatch = { ...rest };
  for (const field of DIRECTORY_FIELDS) {
    if (field in patch) patch[field] = sanitizeDir(updates[field]) ?? null;
  }
  return patch;
};

/**
 * useSettings - 组合层
 * 负责：
 * - 组合 useSettingsForm、useDirectorySettings、useSettingsMetadata
 * - 保存设置逻辑
 * - 重置设置逻辑
 */
export function useSettings(): UseSettingsResult {
  const { t } = useTranslation();
  const { data } = useSettingsQuery();
  const saveMutation = useSaveSettingsMutation();
  const patchMutation = usePatchSettingsMutation();
  const queryClient = useQueryClient();

  // 1️⃣ 表单状态管理
  const {
    settings,
    isLoading: isFormLoading,
    initialLanguage,
    updateSettings,
    resetSettings: resetForm,
    syncLanguage,
  } = useSettingsForm();

  // 2️⃣ 目录管理
  const {
    appConfigDir,
    resolvedDirs,
    isLoading: isDirectoryLoading,
    initialAppConfigDir,
    updateDirectory,
    updateAppConfigDir,
    browseDirectory,
    browseAppConfigDir,
    resetDirectory,
    resetAppConfigDir,
    resetAllDirectories,
  } = useDirectorySettings({
    settings,
    onUpdateSettings: updateSettings,
  });

  // 3️⃣ 元数据管理
  const {
    isPortable,
    requiresRestart,
    isLoading: isMetadataLoading,
    acknowledgeRestart,
    setRequiresRestart,
  } = useSettingsMetadata();

  // 重置设置
  const resetSettings = useCallback(() => {
    resetForm(data ?? null);
    syncLanguage(initialLanguage);
    resetAllDirectories(
      Object.fromEntries(
        Object.entries(DIRECTORY_KEY_TO_SETTINGS_FIELD).map(([key, field]) => [
          key,
          sanitizeDir(data?.[field]),
        ]),
      ) as Partial<Record<AppDirectoryKey, string | undefined>>,
    );
    setRequiresRestart(false);
  }, [
    data,
    initialLanguage,
    resetForm,
    syncLanguage,
    resetAllDirectories,
    setRequiresRestart,
  ]);

  // 同步 Claude 插件集成配置到 ~/.claude/settings.json
  // 返回 true 表示已执行过 syncCurrentProvidersLiveSafe，调用方可跳过重复同步
  // prevEnabled 必须由调用方在 saveMutation 之前从实时缓存（queryClient.getQueryData）捕获，
  // 避免 useCallback closure 中 data 因未 re-render 而滞后导致的快速连切 race。
  const syncClaudePluginIfChanged = useCallback(
    async (
      enabled: boolean | undefined,
      prevEnabled: boolean | undefined,
    ): Promise<boolean> => {
      if (enabled === undefined || enabled === prevEnabled) return false;
      try {
        if (enabled) {
          const currentId = await providersApi.getCurrent("claude");
          let isOfficial = false;
          if (currentId) {
            const allProviders = await providersApi.getAll("claude");
            isOfficial = allProviders[currentId]?.category === "official";
          }
          await settingsApi.applyClaudePluginConfig({ official: isOfficial });
        } else {
          await settingsApi.applyClaudePluginConfig({ official: true });
        }

        const syncResult = await syncCurrentProvidersLiveSafe();
        if (!syncResult.ok) {
          console.warn(
            "[useSettings] Failed to sync providers after toggling Claude plugin",
            syncResult.error,
          );
          toast.error(t("notifications.syncClaudePluginFailed"));
        }
        return true;
      } catch (error) {
        console.warn(
          "[useSettings] Failed to sync Claude plugin config",
          error,
        );
        toast.error(t("notifications.syncClaudePluginFailed"));
        return false;
      }
    },
    [t],
  );

  // Immediate save for the General and other tabs.
  // CCS-1028: only the changed keys are sent (settingsApi.patch), so values
  // changed meanwhile by the tray, the onboarding wizard, acknowledge flags
  // or the backend are not reverted by a stale form snapshot. Side effects
  // run for the patched keys only.
  const autoSaveSettings = useCallback(
    async (updates: Partial<SettingsFormState>): Promise<SaveResult | null> => {
      if (!settings) return null;

      try {
        const patch = toSettingsPatch(updates);
        // Read the last persisted values from the live cache before the
        // write; `data` in this closure can lag behind a re-render.
        const previous =
          queryClient.getQueryData<Settings>(queryKeys.settings) ?? data;

        if (FULL_SAVE_KEYS.some((key) => key in patch)) {
          // These keys have side effects only save_settings performs; save
          // them on top of the current backend settings, not the form.
          const {
            webdavSync: _ignoredWebdavSync,
            s3Sync: _ignoredS3Sync,
            ...current
          } = await settingsApi.get();
          const next = { ...current } as Record<string, unknown>;
          for (const [key, value] of Object.entries(patch)) {
            next[key] = value ?? undefined;
          }
          await saveMutation.mutateAsync(next as Settings);
        } else {
          await patchMutation.mutateAsync(patch);
        }

        // 如果开机自启状态改变，调用系统 API
        if (
          updates.launchOnStartup !== undefined &&
          updates.launchOnStartup !== previous?.launchOnStartup
        ) {
          try {
            await settingsApi.setAutoLaunch(updates.launchOnStartup);
          } catch (error) {
            console.error("Failed to update auto-launch:", error);
            toast.error(t("settings.autoLaunchFailed"));
          }
        }

        // Claude Code 初次安装确认：开=写入 hasCompletedOnboarding=true；关=删除该字段
        const nextSkipClaudeOnboarding = updates.skipClaudeOnboarding;
        if (
          nextSkipClaudeOnboarding !== undefined &&
          nextSkipClaudeOnboarding !== (previous?.skipClaudeOnboarding ?? false)
        ) {
          try {
            if (nextSkipClaudeOnboarding) {
              await settingsApi.applyClaudeOnboardingSkip();
            } else {
              await settingsApi.clearClaudeOnboardingSkip();
            }
          } catch (error) {
            console.warn(
              "[useSettings] Failed to sync Claude onboarding skip",
              error,
            );
            toast.error(
              nextSkipClaudeOnboarding
                ? t("notifications.skipClaudeOnboardingFailed")
                : t("notifications.clearClaudeOnboardingSkipFailed"),
            );
          }
        }

        const pluginSynced = await syncClaudePluginIfChanged(
          updates.enableClaudePluginIntegration,
          previous?.enableClaudePluginIntegration,
        );

        if (!pluginSynced && directoriesChanged(previous, updates)) {
          const syncResult = await syncCurrentProvidersLiveSafe();
          if (!syncResult.ok) {
            console.warn(
              "[useSettings] Failed to sync current providers after directory change",
              syncResult.error,
            );
          }
        }

        // 持久化语言偏好
        try {
          if (typeof window !== "undefined" && updates.language) {
            window.localStorage.setItem("language", updates.language);
          }
        } catch (error) {
          console.warn(
            "[useSettings] Failed to persist language preference",
            error,
          );
        }

        // 更新托盘菜单
        try {
          await providersApi.updateTrayMenu();
        } catch (error) {
          console.warn("[useSettings] Failed to refresh tray menu", error);
        }

        return { requiresRestart: false };
      } catch (error) {
        console.error("[useSettings] Failed to auto-save settings", error);
        toast.error(
          t("notifications.settingsSaveFailed", {
            error: (error as Error)?.message ?? String(error),
          }),
        );
        throw error;
      }
    },
    [
      data,
      patchMutation,
      queryClient,
      saveMutation,
      settings,
      syncClaudePluginIfChanged,
      t,
    ],
  );

  // 完整保存设置（用于 Advanced 标签页的手动保存）
  // 包含所有系统 API 调用和完整的验证流程
  const saveSettings = useCallback(
    async (
      overrides?: Partial<SettingsFormState>,
      options?: { silent?: boolean },
    ): Promise<SaveResult | null> => {
      const mergedSettings = settings ? { ...settings, ...overrides } : null;
      if (!mergedSettings) return null;
      try {
        const sanitizedAppDir = sanitizeDir(appConfigDir);
        const previousAppDir = initialAppConfigDir;
        const {
          webdavSync: _ignoredWebdavSync,
          s3Sync: _ignoredS3Sync,
          ...restSettings
        } = mergedSettings;

        const payload: Settings = {
          ...restSettings,
          ...sanitizedDirectories(mergedSettings),
          language: mergedSettings.language,
        };

        // 在 mutate 之前从实时缓存捕获上一次持久化的插件集成状态，
        // 避免 closure 里的 data 因 React 尚未 re-render 而滞后
        const prevPluginEnabled = queryClient.getQueryData<Settings>(
          queryKeys.settings,
        )?.enableClaudePluginIntegration;

        await saveMutation.mutateAsync(payload);

        await settingsApi.setAppConfigDirOverride(sanitizedAppDir ?? null);

        // 只在开机自启状态真正改变时调用系统 API
        if (
          payload.launchOnStartup !== undefined &&
          payload.launchOnStartup !== data?.launchOnStartup
        ) {
          try {
            await settingsApi.setAutoLaunch(payload.launchOnStartup);
          } catch (error) {
            console.error("Failed to update auto-launch:", error);
            toast.error(t("settings.autoLaunchFailed"));
          }
        }

        // Claude Code 初次安装确认：开=写入 hasCompletedOnboarding=true；关=删除该字段
        const prevSkipClaudeOnboarding = data?.skipClaudeOnboarding ?? false;
        const nextSkipClaudeOnboarding = payload.skipClaudeOnboarding ?? false;
        if (nextSkipClaudeOnboarding !== prevSkipClaudeOnboarding) {
          try {
            if (nextSkipClaudeOnboarding) {
              await settingsApi.applyClaudeOnboardingSkip();
            } else {
              await settingsApi.clearClaudeOnboardingSkip();
            }
          } catch (error) {
            console.warn(
              "[useSettings] Failed to sync Claude onboarding skip",
              error,
            );
            toast.error(
              nextSkipClaudeOnboarding
                ? t("notifications.skipClaudeOnboardingFailed")
                : t("notifications.clearClaudeOnboardingSkipFailed"),
            );
          }
        }

        const pluginSynced = await syncClaudePluginIfChanged(
          payload.enableClaudePluginIntegration,
          prevPluginEnabled,
        );

        try {
          if (typeof window !== "undefined" && payload.language) {
            window.localStorage.setItem("language", payload.language);
          }
        } catch (error) {
          console.warn(
            "[useSettings] Failed to persist language preference",
            error,
          );
        }

        try {
          await providersApi.updateTrayMenu();
        } catch (error) {
          console.warn("[useSettings] Failed to refresh tray menu", error);
        }

        // When any app directory override changed (Hermes included,
        // CCS-1027), write the current providers back to the live configs,
        // unless the plugin sync already did.
        if (!pluginSynced && directoriesChanged(data, payload)) {
          const syncResult = await syncCurrentProvidersLiveSafe();
          if (!syncResult.ok) {
            console.warn(
              "[useSettings] Failed to sync current providers after directory change",
              syncResult.error,
            );
          }
        }

        const appDirChanged = sanitizedAppDir !== (previousAppDir ?? undefined);
        setRequiresRestart(appDirChanged);

        if (!options?.silent) {
          toast.success(t("notifications.settingsSaved"), {
            closeButton: true,
          });
        }

        return { requiresRestart: appDirChanged };
      } catch (error) {
        console.error("[useSettings] Failed to save settings", error);
        toast.error(
          t("notifications.settingsSaveFailed", {
            error: (error as Error)?.message ?? String(error),
          }),
        );
        throw error;
      }
    },
    [
      appConfigDir,
      data,
      initialAppConfigDir,
      queryClient,
      saveMutation,
      settings,
      setRequiresRestart,
      syncClaudePluginIfChanged,
      t,
    ],
  );

  const isLoading = useMemo(
    () => isFormLoading || isDirectoryLoading || isMetadataLoading,
    [isFormLoading, isDirectoryLoading, isMetadataLoading],
  );

  return {
    settings,
    isLoading,
    isSaving: saveMutation.isPending,
    isPortable,
    appConfigDir,
    resolvedDirs,
    requiresRestart,
    updateSettings,
    updateDirectory,
    updateAppConfigDir,
    browseDirectory,
    browseAppConfigDir,
    resetDirectory,
    resetAppConfigDir,
    saveSettings,
    autoSaveSettings,
    resetSettings,
    acknowledgeRestart,
  };
}
