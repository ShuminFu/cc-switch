import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { motion, AnimatePresence } from "framer-motion";
import { toast } from "sonner";
import {
  Plus,
  Book,
  Brain,
  Wrench,
  History,
  Download,
  FolderArchive,
  Search,
  FolderOpen,
  KeyRound,
  Shield,
  Cpu,
  LayoutDashboard,
} from "lucide-react";
import type { VisibleApps } from "@/types";
import type { AppId } from "@/lib/api";
import { hermesApi } from "@/lib/api/hermes";
import { APP_CAPABILITIES } from "@/config/appConfig";
import type { View } from "@/hooks/useAppNavigation";
import { useOpenHermesWebUI } from "@/hooks/useHermes";
import { useScanUnmanagedSkills } from "@/hooks/useSkills";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { AppSwitcher } from "@/components/AppSwitcher";
import { McpIcon } from "@/components/BrandIcons";
import {
  getSkillsPageHeaderActions,
  type SkillsPageSource,
} from "@/components/skills/SkillsPage";
import type { AppPanelRefs } from "@/components/app/AppViewContent";

const ACTION_BUTTON_CLASS = "hover:bg-black/5 dark:hover:bg-white/5";
const FEATURE_BUTTON_CLASS =
  "text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5 w-8 px-2";
const ADD_ACTION_BUTTON_CLASS =
  "bg-orange-500 hover:bg-orange-600 dark:bg-orange-500 dark:hover:bg-orange-600 text-white shadow-lg shadow-orange-500/30 dark:shadow-orange-500/40 rounded-full w-8 h-8";

/** Feature button that collapses (animated) when the app lacks the feature. */
function CollapsibleFeatureButton({
  visible,
  title,
  onClick,
  children,
}: {
  visible: boolean;
  title: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      onClick={onClick}
      className={cn(
        "text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5",
        "transition-all duration-200 ease-in-out overflow-hidden",
        visible
          ? "opacity-100 w-8 scale-100 px-2"
          : "opacity-0 w-0 scale-75 pointer-events-none px-0 -ml-1",
      )}
      title={title}
    >
      {children}
    </Button>
  );
}

function FeatureButton({
  title,
  onClick,
  children,
}: {
  title: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      onClick={onClick}
      className={FEATURE_BUTTON_CLASS}
      title={title}
    >
      {children}
    </Button>
  );
}

interface AppToolbarProps {
  currentView: View;
  activeApp: AppId;
  visibleApps: VisibleApps;
  compact: boolean;
  panelRefs: AppPanelRefs;
  skillsDiscoverySource: SkillsPageSource;
  onSwitchApp: (appId: AppId) => void;
  onNavigate: (view: View) => void;
  onOpenSkillsDiscovery: () => void;
  onAddProvider: () => void;
}

/** Right-hand header actions for the current view. */
export function AppToolbar({
  currentView,
  activeApp,
  visibleApps,
  compact,
  panelRefs,
  skillsDiscoverySource,
  onSwitchApp,
  onNavigate,
  onOpenSkillsDiscovery,
  onAddProvider,
}: AppToolbarProps) {
  const { t } = useTranslation();
  const capabilities = APP_CAPABILITIES[activeApp];

  // 订阅未管理 Skill 的共享缓存（实际扫描由 UnifiedSkillsPanel 进入页面时触发）。
  // 这里 enabled 默认 false，仅用于「导入」按钮的绿点提示，不主动发起扫描。
  const { data: unmanagedSkills } = useScanUnmanagedSkills();
  const hasUnmanagedSkills = (unmanagedSkills?.length ?? 0) > 0;

  const [launchDashboardOpen, setLaunchDashboardOpen] = useState(false);
  const openHermesWebUI = useOpenHermesWebUI(() =>
    setLaunchDashboardOpen(true),
  );

  const featureButtons = (() => {
    switch (capabilities.toolbar) {
      case "hermes":
        return (
          <>
            <FeatureButton
              title={t("skills.manage")}
              onClick={() => onNavigate("skills")}
            >
              <Wrench className="w-4 h-4" />
            </FeatureButton>
            <FeatureButton
              title={t("hermes.memory.title")}
              onClick={() => onNavigate("hermesMemory")}
            >
              <Brain className="w-4 h-4" />
            </FeatureButton>
            <FeatureButton
              title={t("hermes.webui.open")}
              onClick={() => void openHermesWebUI()}
            >
              <LayoutDashboard className="w-4 h-4" />
            </FeatureButton>
            <FeatureButton
              title={t("mcp.title")}
              onClick={() => onNavigate("mcp")}
            >
              <McpIcon size={16} />
            </FeatureButton>
          </>
        );
      case "openclaw":
        return (
          <>
            <FeatureButton
              title={t("workspace.manage")}
              onClick={() => onNavigate("workspace")}
            >
              <FolderOpen className="w-4 h-4" />
            </FeatureButton>
            <FeatureButton
              title={t("openclaw.env.title")}
              onClick={() => onNavigate("openclawEnv")}
            >
              <KeyRound className="w-4 h-4" />
            </FeatureButton>
            <FeatureButton
              title={t("openclaw.tools.title")}
              onClick={() => onNavigate("openclawTools")}
            >
              <Shield className="w-4 h-4" />
            </FeatureButton>
            <FeatureButton
              title={t("openclaw.agents.title")}
              onClick={() => onNavigate("openclawAgents")}
            >
              <Cpu className="w-4 h-4" />
            </FeatureButton>
            <FeatureButton
              title={t("sessionManager.title")}
              onClick={() => onNavigate("sessions")}
            >
              <History className="w-4 h-4" />
            </FeatureButton>
          </>
        );
      default:
        return (
          <>
            <CollapsibleFeatureButton
              visible={capabilities.skills}
              title={t("skills.manage")}
              onClick={() => onNavigate("skills")}
            >
              <Wrench className="flex-shrink-0 w-4 h-4" />
            </CollapsibleFeatureButton>
            <FeatureButton
              title={t("prompts.manage")}
              onClick={() => onNavigate("prompts")}
            >
              <Book className="w-4 h-4" />
            </FeatureButton>
            <CollapsibleFeatureButton
              visible={capabilities.sessions}
              title={t("sessionManager.title")}
              onClick={() => onNavigate("sessions")}
            >
              <History className="flex-shrink-0 w-4 h-4" />
            </CollapsibleFeatureButton>
            <FeatureButton
              title={t("mcp.title")}
              onClick={() => onNavigate("mcp")}
            >
              <McpIcon size={16} />
            </FeatureButton>
          </>
        );
    }
  })();

  return (
    <div
      className="flex shrink-0 items-center gap-1.5 ml-auto"
      style={{ WebkitAppRegion: "no-drag" }}
    >
      {currentView === "prompts" && (
        <Button
          variant="ghost"
          size="sm"
          onClick={() => panelRefs.prompt.current?.openAdd()}
          className={ACTION_BUTTON_CLASS}
        >
          <Plus className="w-4 h-4 mr-2" />
          {t("prompts.add")}
        </Button>
      )}
      {currentView === "mcp" && (
        <>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => panelRefs.mcp.current?.openImport()}
            className={ACTION_BUTTON_CLASS}
          >
            <Download className="w-4 h-4 mr-2" />
            {t("mcp.importExisting")}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => panelRefs.mcp.current?.openAdd()}
            className={ACTION_BUTTON_CLASS}
          >
            <Plus className="w-4 h-4 mr-2" />
            {t("mcp.addMcp")}
          </Button>
        </>
      )}
      {currentView === "skills" && (
        <>
          <Button
            variant="ghost"
            size="sm"
            onClick={() =>
              panelRefs.unifiedSkills.current?.openRestoreFromBackup()
            }
            className={ACTION_BUTTON_CLASS}
          >
            <History className="w-4 h-4 mr-2" />
            {t("skills.restoreFromBackup.button")}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={() =>
              panelRefs.unifiedSkills.current?.openInstallFromZip()
            }
            className={ACTION_BUTTON_CLASS}
          >
            <FolderArchive className="w-4 h-4 mr-2" />
            {t("skills.installFromZip.button")}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => panelRefs.unifiedSkills.current?.openImport()}
            className={cn("relative", ACTION_BUTTON_CLASS)}
            title={
              hasUnmanagedSkills ? t("skills.unmanagedAvailable") : undefined
            }
          >
            <Download className="w-4 h-4 mr-2" />
            {t("skills.import")}
            {hasUnmanagedSkills && (
              <span
                className="absolute top-1 right-1 h-2 w-2 rounded-full bg-green-500"
                aria-hidden="true"
              />
            )}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={onOpenSkillsDiscovery}
            className={ACTION_BUTTON_CLASS}
          >
            <Search className="w-4 h-4 mr-2" />
            {t("skills.discover")}
          </Button>
        </>
      )}
      {currentView === "skillsDiscovery" &&
        getSkillsPageHeaderActions(skillsDiscoverySource).map(
          ({ key, labelKey, Icon, execute }) => (
            <Button
              key={key}
              variant="ghost"
              size="sm"
              onClick={() => execute(panelRefs.skillsPage.current)}
              className={ACTION_BUTTON_CLASS}
            >
              <Icon className="w-4 h-4 mr-2" />
              {t(labelKey)}
            </Button>
          ),
        )}
      {currentView === "providers" && (
        <>
          <AppSwitcher
            activeApp={activeApp}
            onSwitch={onSwitchApp}
            visibleApps={visibleApps}
            compact={compact}
          />

          <div className="flex items-center gap-1 p-1 bg-muted rounded-xl">
            <AnimatePresence mode="wait">
              <motion.div
                key={capabilities.toolbar}
                className="flex items-center gap-1"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                transition={{ duration: 0.15 }}
              >
                {featureButtons}
              </motion.div>
            </AnimatePresence>
          </div>

          <Button
            onClick={onAddProvider}
            size="icon"
            className={`ml-2 ${ADD_ACTION_BUTTON_CLASS}`}
          >
            <Plus className="w-5 h-5" />
          </Button>
        </>
      )}

      <ConfirmDialog
        isOpen={launchDashboardOpen}
        title={t("hermes.webui.launchConfirmTitle")}
        message={t("hermes.webui.launchConfirmMessage")}
        confirmText={t("hermes.webui.launchConfirmAction")}
        variant="info"
        onConfirm={() => {
          setLaunchDashboardOpen(false);
          void (async () => {
            try {
              await hermesApi.launchDashboard();
              toast.success(t("hermes.webui.launching"));
            } catch (error) {
              toast.error(t("hermes.webui.launchFailed"), {
                description: extractErrorMessage(error) || undefined,
              });
            }
          })();
        }}
        onCancel={() => setLaunchDashboardOpen(false)}
      />
    </div>
  );
}
