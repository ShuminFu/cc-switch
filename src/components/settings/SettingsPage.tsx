/**
 * Settings view. Every tab but General is its own lazy chunk
 * (CCS-1105/1209): the usage dashboard (recharts), the proxy panels and
 * the advanced sections load when their tab is opened.
 */
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { m } from "framer-motion";
import { Loader2, Save } from "lucide-react";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Button } from "@/components/ui/button";
import { settingsApi } from "@/lib/api";
import { useSettings } from "@/hooks/useSettings";
import { useImportExport } from "@/hooks/useImportExport";
import type { SettingsFormState } from "@/hooks/useSettings";
import { logError } from "@/lib/log";
import { SettingsSearch } from "./SettingsSearch";
import { RestartPromptDialog } from "./RestartPromptDialog";
import { useSettingsReveal } from "./useSettingsReveal";
// The default tab ships with the page; the others are lazy chunks.
import GeneralTab from "./tabs/GeneralTab";

const AdvancedTab = lazy(() => import("./tabs/AdvancedTab"));
const ProxyTabContent = lazy(() =>
  import("./ProxyTabContent").then((mod) => ({
    default: mod.ProxyTabContent,
  })),
);
const AuthCenterPanel = lazy(() =>
  import("./AuthCenterPanel").then((mod) => ({
    default: mod.AuthCenterPanel,
  })),
);
const AboutSection = lazy(() =>
  import("./AboutSection").then((mod) => ({ default: mod.AboutSection })),
);
const UsageDashboard = lazy(() =>
  import("@/components/usage/UsageDashboard").then((mod) => ({
    default: mod.UsageDashboard,
  })),
);

const TabFallback = () => (
  <div className="flex justify-center py-8">
    <Loader2 className="h-6 w-6 animate-spin text-muted-foreground" />
  </div>
);

function LazyTab({
  value,
  className = "space-y-6 mt-0 pb-4",
  anchor,
  children,
}: {
  value: string;
  className?: string;
  anchor?: string;
  children: ReactNode;
}) {
  return (
    <TabsContent
      value={value}
      className={className}
      data-settings-anchor={anchor}
    >
      <Suspense fallback={<TabFallback />}>{children}</Suspense>
    </TabsContent>
  );
}

interface SettingsDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onImportSuccess?: () => void | Promise<void>;
  defaultTab?: string;
  /** Setting to reveal on open (settings search deep link, CCS-736). */
  anchor?: string;
  /** Changes on every request so the same anchor can be revealed again. */
  anchorRequest?: number;
}

export function SettingsPage({
  open,
  onOpenChange,
  onImportSuccess,
  defaultTab = "general",
  anchor,
  anchorRequest,
}: SettingsDialogProps) {
  const { t } = useTranslation();
  const settingsState = useSettings();
  const {
    settings,
    isLoading,
    isSaving,
    isPortable,
    updateSettings,
    saveSettings,
    autoSaveSettings,
    requiresRestart,
    acknowledgeRestart,
  } = settingsState;
  const importExport = useImportExport({ onImportSuccess });
  const { clearSelection, resetStatus } = importExport;

  const [activeTab, setActiveTab] = useState<string>("general");
  const [openSections, setOpenSections] = useState<string[]>([]);
  const [showRestartPrompt, setShowRestartPrompt] = useState(false);
  const tabScrollContainerRef = useRef<HTMLDivElement>(null);
  const { revealSetting, pendingAnchor } = useSettingsReveal({
    containerRef: tabScrollContainerRef,
    activeTab,
    setActiveTab,
    openSections,
    setOpenSections,
  });

  useEffect(() => {
    if (open) {
      setActiveTab(defaultTab);
      resetStatus();
    }
  }, [open, resetStatus, defaultTab]);

  // After the default tab, so a deep-linked setting wins (CCS-736).
  useEffect(() => {
    if (open && anchor) revealSetting(anchor);
  }, [open, anchor, anchorRequest, revealSetting]);

  useEffect(() => {
    if (requiresRestart) setShowRestartPrompt(true);
  }, [requiresRestart]);

  useLayoutEffect(() => {
    if (tabScrollContainerRef.current && !pendingAnchor) {
      tabScrollContainerRef.current.scrollTop = 0;
    }
    // Only on tab changes; a pending anchor scrolls itself.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeTab]);

  const closeAfterSave = useCallback(() => {
    // 保存成功后关闭：不再重置语言，避免需要“保存两次”才生效
    acknowledgeRestart();
    clearSelection();
    resetStatus();
    onOpenChange(false);
  }, [acknowledgeRestart, clearSelection, onOpenChange, resetStatus]);

  const handleSave = useCallback(async () => {
    try {
      const result = await saveSettings(undefined, { silent: false });
      if (!result) return;
      if (result.requiresRestart) {
        setShowRestartPrompt(true);
        return;
      }
      closeAfterSave();
    } catch (error) {
      logError("[SettingsPage] Failed to save settings", error);
    }
  }, [closeAfterSave, saveSettings]);

  const handleRestartLater = useCallback(() => {
    setShowRestartPrompt(false);
    closeAfterSave();
  }, [closeAfterSave]);

  const handleRestartNow = useCallback(async () => {
    setShowRestartPrompt(false);
    if (import.meta.env.DEV) {
      toast.success(t("settings.devModeRestartHint"), { closeButton: true });
      closeAfterSave();
      return;
    }
    try {
      await settingsApi.restart();
    } catch (error) {
      logError("[SettingsPage] Failed to restart app", error);
      toast.error(t("settings.restartFailed"));
    } finally {
      closeAfterSave();
    }
  }, [closeAfterSave, t]);

  // 通用设置即时保存（无需手动点击）
  // 使用 autoSaveSettings 避免误触发系统 API（开机自启、Claude 插件等）
  // 返回保存是否成功：需要在保存成功后追加动作的调用方（如统一会话历史
  // 关闭后的备份还原）据此短路，其余调用方可忽略返回值。
  const handleAutoSave = useCallback(
    async (updates: Partial<SettingsFormState>): Promise<boolean> => {
      if (!settings) return false;
      // Capture the old values before the optimistic update so a failed
      // save is rolled back in the form instead of lingering there.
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
        logError("[SettingsPage] Failed to autosave settings", error);
        updateSettings(previousValues);
        // autoSaveSettings already showed the failure (CCS-1025).
        return false;
      }
    },
    [autoSaveSettings, settings, updateSettings],
  );

  const isBusy = isLoading && !settings;

  return (
    <div className="flex flex-col h-full overflow-hidden px-6">
      {isBusy ? (
        <div className="flex flex-1 items-center justify-center">
          <Loader2 className="h-8 w-8 animate-spin text-muted-foreground" />
        </div>
      ) : (
        <Tabs
          value={activeTab}
          onValueChange={setActiveTab}
          className="flex flex-col h-full"
        >
          <SettingsSearch onReveal={revealSetting} />
          <TabsList className="grid w-full grid-cols-6 mb-6 glass rounded-lg">
            <TabsTrigger value="general">
              {t("settings.tabGeneral")}
            </TabsTrigger>
            <TabsTrigger value="proxy">{t("settings.tabProxy")}</TabsTrigger>
            <TabsTrigger value="auth">{t("settings.tabAuth")}</TabsTrigger>
            <TabsTrigger value="advanced">
              {t("settings.tabAdvanced")}
            </TabsTrigger>
            <TabsTrigger value="usage">{t("usage.title")}</TabsTrigger>
            <TabsTrigger value="about">{t("common.about")}</TabsTrigger>
          </TabsList>

          <div className="flex-1 min-h-0 flex flex-col">
            <div
              ref={tabScrollContainerRef}
              className="flex-1 overflow-y-auto overflow-x-hidden pr-2"
            >
              <LazyTab value="general" className="space-y-6 mt-0">
                {settings ? (
                  <GeneralTab
                    settings={settings}
                    onAutoSave={handleAutoSave}
                    updateSettings={updateSettings}
                  />
                ) : null}
              </LazyTab>

              <LazyTab value="proxy">
                {settings ? (
                  <ProxyTabContent
                    settings={settings}
                    onAutoSave={handleAutoSave}
                    openSections={openSections}
                    onOpenSectionsChange={setOpenSections}
                  />
                ) : null}
              </LazyTab>

              <LazyTab value="auth">
                <m.div
                  initial={{ opacity: 0, y: 10 }}
                  animate={{ opacity: 1, y: 0 }}
                  transition={{ duration: 0.3 }}
                  className="space-y-6"
                  data-settings-anchor="authCenter"
                >
                  <AuthCenterPanel />
                </m.div>
              </LazyTab>

              <LazyTab value="advanced">
                {settings ? (
                  <AdvancedTab
                    settings={settings}
                    onAutoSave={handleAutoSave}
                    openSections={openSections}
                    onOpenSectionsChange={setOpenSections}
                    dirs={settingsState}
                    importExport={importExport}
                  />
                ) : null}
              </LazyTab>

              <LazyTab value="about" className="mt-0" anchor="about">
                <AboutSection isPortable={isPortable} />
              </LazyTab>

              <LazyTab value="usage" className="mt-0" anchor="usage">
                <UsageDashboard
                  refreshIntervalMs={settings?.usageDashboardRefreshIntervalMs}
                  onRefreshIntervalChange={(usageDashboardRefreshIntervalMs) =>
                    handleAutoSave({ usageDashboardRefreshIntervalMs })
                  }
                />
              </LazyTab>
            </div>

            {activeTab === "advanced" && settings && (
              <div
                className="flex-shrink-0 pt-4 border-t border-border-default"
                style={{ backgroundColor: "hsl(var(--background))" }}
              >
                <div className="px-6 flex items-center justify-end gap-3">
                  <Button onClick={handleSave} disabled={isSaving}>
                    {isSaving ? (
                      <span className="inline-flex items-center gap-2">
                        <Loader2 className="h-4 w-4 animate-spin" />
                        {t("settings.saving")}
                      </span>
                    ) : (
                      <>
                        <Save className="mr-2 h-4 w-4" />
                        {t("common.save")}
                      </>
                    )}
                  </Button>
                </div>
              </div>
            )}
          </div>
        </Tabs>
      )}

      <RestartPromptDialog
        open={showRestartPrompt}
        onLater={handleRestartLater}
        onNow={handleRestartNow}
      />
    </div>
  );
}
