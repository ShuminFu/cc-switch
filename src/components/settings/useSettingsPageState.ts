import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { toast } from "sonner";
import { settingsApi } from "@/lib/api";
import { revealSettingsSection } from "@/components/settings/SettingsSearch";
import type { SettingsSearchEntry } from "@/components/settings/settingsSearchIndex";
import { useDebouncedSave } from "@/hooks/useDebouncedSave";
import { useInstalledSkills } from "@/hooks/useSkills";
import { useSettings } from "@/hooks/useSettings";
import { useImportExport } from "@/hooks/useImportExport";
import { useTranslation } from "react-i18next";
import type { SettingsFormState } from "@/hooks/useSettings";
import { logger } from "@/lib/log";

export interface SettingsDialogProps {
  open: boolean;
  /** Kept for callers; settings save as they change, so the page never closes itself. */
  onOpenChange: (open: boolean) => void;
  onImportSuccess?: () => void | Promise<void>;
  defaultTab?: string;
  /** FEAT-14: a section to open and scroll to (settings search id). */
  defaultSection?: string;
}

/** REF-26: state and handlers of `SettingsPage`. */
export function useSettingsPageState({
  open,
  onImportSuccess,
  defaultTab = "general",
  defaultSection,
}: SettingsDialogProps) {
  const { t } = useTranslation();
  const {
    settings,
    isLoading,
    isPortable,
    appConfigDir,
    resolvedDirs,
    updateSettings,
    updateDirectory,
    updateAppConfigDir,
    browseDirectory,
    browseAppConfigDir,
    resetDirectory,
    resetAppConfigDir,
    saveSettings,
    autoSaveSettings,
    requiresRestart,
    acknowledgeRestart,
  } = useSettings();

  const {
    selectedFile,
    status: importStatus,
    errorMessage,
    backupId,
    isImporting,
    passphrasePrompt,
    selectImportFile,
    importConfig,
    submitImportPassphrase,
    cancelImportPassphrase,
    exportConfig,
    clearSelection,
    resetStatus,
  } = useImportExport({ onImportSuccess });

  const { data: installedSkills } = useInstalledSkills();

  const [activeTab, setActiveTab] = useState<string>("general");
  const [showRestartPrompt, setShowRestartPrompt] = useState(false);
  const tabScrollContainerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (open) {
      setActiveTab(defaultTab);
      resetStatus();
    }
  }, [open, resetStatus, defaultTab]);

  useEffect(() => {
    if (!open || !defaultSection) return;
    const frame = requestAnimationFrame(() =>
      revealSettingsSection(defaultSection),
    );
    return () => cancelAnimationFrame(frame);
  }, [open, defaultSection, isLoading]);

  useEffect(() => {
    if (requiresRestart) {
      setShowRestartPrompt(true);
    }
  }, [requiresRestart]);

  useLayoutEffect(() => {
    if (tabScrollContainerRef.current) {
      tabScrollContainerRef.current.scrollTop = 0;
    }
  }, [activeTab]);

  // UX-08: Advanced saves like every other tab — directory edits are saved
  // shortly after the last change, and any pending save is flushed when the
  // tab changes or the page closes, so nothing is silently left unsaved.
  const directoryAutoSave = useDebouncedSave(async () => {
    try {
      await saveSettings(undefined, { silent: true });
    } catch (error) {
      logger.error("[SettingsPage] Failed to save directory settings", error);
    }
  });
  const { flush: flushDirectorySave, schedule: scheduleDirectorySave } =
    directoryAutoSave;

  useEffect(() => {
    if (!open) flushDirectorySave();
  }, [open, flushDirectorySave]);

  const handleTabChange = useCallback(
    (tab: string) => {
      flushDirectorySave();
      setActiveTab(tab);
    },
    [flushDirectorySave],
  );

  const handleSearchSelect = useCallback(
    (entry: SettingsSearchEntry) => {
      handleTabChange(entry.tab);
      // Wait for the tab's content to mount before revealing the section.
      requestAnimationFrame(() => revealSettingsSection(entry.id));
    },
    [handleTabChange],
  );

  const handleDirectoryChange = useCallback(
    (...args: Parameters<typeof updateDirectory>) => {
      updateDirectory(...args);
      scheduleDirectorySave();
    },
    [updateDirectory, scheduleDirectorySave],
  );
  const handleAppConfigDirChange = useCallback(
    (value?: string) => {
      updateAppConfigDir(value);
      scheduleDirectorySave();
    },
    [updateAppConfigDir, scheduleDirectorySave],
  );
  const handleBrowseDirectory = useCallback(
    async (...args: Parameters<typeof browseDirectory>) => {
      await browseDirectory(...args);
      scheduleDirectorySave();
    },
    [browseDirectory, scheduleDirectorySave],
  );
  const handleBrowseAppConfigDir = useCallback(async () => {
    await browseAppConfigDir();
    scheduleDirectorySave();
  }, [browseAppConfigDir, scheduleDirectorySave]);
  const handleResetDirectory = useCallback(
    async (...args: Parameters<typeof resetDirectory>) => {
      await resetDirectory(...args);
      scheduleDirectorySave();
    },
    [resetDirectory, scheduleDirectorySave],
  );
  const handleResetAppConfigDir = useCallback(async () => {
    await resetAppConfigDir();
    scheduleDirectorySave();
  }, [resetAppConfigDir, scheduleDirectorySave]);

  const handleRestartLater = useCallback(() => {
    setShowRestartPrompt(false);
    acknowledgeRestart();
  }, [acknowledgeRestart]);

  const handleRestartNow = useCallback(async () => {
    setShowRestartPrompt(false);
    acknowledgeRestart();
    if (import.meta.env.DEV) {
      toast.success(t("settings.devModeRestartHint"), { closeButton: true });
      return;
    }

    try {
      await settingsApi.restart();
    } catch (error) {
      logger.error("[SettingsPage] Failed to restart app", error);
      toast.error(t("settings.restartFailed"));
    }
  }, [acknowledgeRestart, t]);

  // 通用设置即时保存（无需手动点击）
  // 使用 autoSaveSettings 避免误触发系统 API（开机自启、Claude 插件等）
  // 返回保存是否成功：需要在保存成功后追加动作的调用方（如统一会话历史
  // 关闭后的备份还原）据此短路，其余调用方可忽略返回值。
  const handleAutoSave = useCallback(
    async (updates: Partial<SettingsFormState>): Promise<boolean> => {
      if (!settings) return false;
      // 乐观更新前捕获旧值：autoSaveSettings 发送的是全量表单状态，后端按
      // diff 触发副作用（如统一会话开关的 live 重写与历史迁移）。保存失败
      // 不回滚的话，失败的变更会滞留在表单里，被之后任意一次无关保存原样
      // 重放，绕过确认弹窗。
      const previousValues = Object.fromEntries(
        Object.keys(updates).map((key) => [
          key,
          settings[key as keyof SettingsFormState],
        ]),
      ) as Partial<SettingsFormState>;
      updateSettings(updates);
      try {
        await autoSaveSettings(updates);
        return true;
      } catch (error) {
        logger.error("[SettingsPage] Failed to autosave settings", error);
        updateSettings(previousValues);
        toast.error(t("settings.saveFailedGeneric"));
        return false;
      }
    },
    [autoSaveSettings, settings, t, updateSettings],
  );

  const isBusy = useMemo(() => isLoading && !settings, [isLoading, settings]);

  return {
    settings,
    isPortable,
    appConfigDir,
    resolvedDirs,
    updateSettings,
    selectedFile,
    importStatus,
    errorMessage,
    backupId,
    isImporting,
    passphrasePrompt,
    selectImportFile,
    importConfig,
    submitImportPassphrase,
    cancelImportPassphrase,
    exportConfig,
    clearSelection,
    installedSkills,
    activeTab,
    showRestartPrompt,
    tabScrollContainerRef,
    handleTabChange,
    handleSearchSelect,
    handleDirectoryChange,
    handleAppConfigDirChange,
    handleBrowseDirectory,
    handleBrowseAppConfigDir,
    handleResetDirectory,
    handleResetAppConfigDir,
    handleRestartLater,
    handleRestartNow,
    handleAutoSave,
    isBusy,
  };
}
