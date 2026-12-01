import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { AnimatePresence, motion } from "framer-motion";
import {
  Blocks,
  Book,
  Brain,
  Cpu,
  Download,
  FilePlus2,
  FolderArchive,
  FolderGit2,
  FolderOpen,
  History,
  KeyRound,
  LayoutDashboard,
  Library,
  Plus,
  Search,
  Shield,
  ShieldCheck,
  Wrench,
} from "lucide-react";
import type { AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { McpIcon } from "@/components/BrandIcons";
import { AppSwitcher } from "@/components/AppSwitcher";
import {
  getSkillsPageHeaderActions,
  type SkillsPageSource,
} from "@/components/skills/SkillsPage";
import type { ViewPanelRefs } from "./viewRegistry";
import type { View } from "./views";

const GHOST_HOVER = "hover:bg-black/5 dark:hover:bg-white/5";
const NAV_BUTTON =
  "text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5";
const ADD_ACTION_BUTTON =
  "bg-orange-500 hover:bg-orange-600 dark:bg-orange-500 dark:hover:bg-orange-600 text-white shadow-lg shadow-orange-500/30 dark:shadow-orange-500/40 rounded-full w-8 h-8";

interface ActionButtonProps {
  icon: ReactNode;
  label: string;
  onClick: () => void;
  className?: string;
  title?: string;
  children?: ReactNode;
}

function ActionButton({
  icon,
  label,
  onClick,
  className,
  title,
  children,
}: ActionButtonProps) {
  return (
    <Button
      variant="ghost"
      size="sm"
      onClick={onClick}
      className={cn(GHOST_HOVER, className)}
      title={title}
    >
      {icon}
      {label}
      {children}
    </Button>
  );
}

interface NavButtonProps {
  icon: ReactNode;
  title: string;
  onClick: () => void;
  /** When set, the button collapses (animated) if the feature is unsupported. */
  supported?: boolean;
}

function NavButton({ icon, title, onClick, supported }: NavButtonProps) {
  return (
    <Button
      variant="ghost"
      size="sm"
      onClick={onClick}
      className={
        supported === undefined
          ? `${NAV_BUTTON} w-8 px-2`
          : cn(
              NAV_BUTTON,
              "transition-all duration-200 ease-in-out overflow-hidden",
              supported
                ? "opacity-100 w-8 scale-100 px-2"
                : "opacity-0 w-0 scale-75 pointer-events-none px-0 -ml-1",
            )
      }
      title={title}
    >
      {icon}
    </Button>
  );
}

export interface AppHeaderActionsProps {
  currentView: View;
  navigate: (view: View) => void;
  refs: ViewPanelRefs;
  hasUnmanagedSkills: boolean;
  skillsDiscoverySource: SkillsPageSource;
  onOpenSkillsDiscovery: () => void;
  activeApp: AppId;
  onSwitchApp: (app: AppId) => void;
  visibleApps: VisibleApps;
  compact: boolean;
  hasSkillsSupport: boolean;
  hasSessionSupport: boolean;
  onOpenHermesWebUI: () => void;
  onAddProvider: () => void;
}

/** Right-hand toolbar of the header: actions for the current view. */
export function AppHeaderActions(props: AppHeaderActionsProps) {
  const { t } = useTranslation();
  const { currentView, refs } = props;
  const icon = (Icon: typeof Plus) => <Icon className="w-4 h-4 mr-2" />;

  switch (currentView) {
    case "prompts":
      return (
        <ActionButton
          icon={icon(Plus)}
          label={t("prompts.add")}
          onClick={() => refs.prompt.current?.openAdd()}
        />
      );
    case "mcp":
      return (
        <>
          <ActionButton
            icon={icon(FolderGit2)}
            label={t("mcp.project.open")}
            onClick={() => refs.mcp.current?.openProject()}
          />
          <ActionButton
            icon={icon(Library)}
            label={t("mcp.registry.browse")}
            onClick={() => refs.mcp.current?.openRegistry()}
          />
          <ActionButton
            icon={icon(Download)}
            label={t("mcp.importExisting")}
            onClick={() => refs.mcp.current?.openImport()}
          />
          <ActionButton
            icon={icon(Plus)}
            label={t("mcp.addMcp")}
            onClick={() => refs.mcp.current?.openAdd()}
          />
        </>
      );
    case "skills":
      return (
        <>
          <ActionButton
            icon={icon(History)}
            label={t("skills.restoreFromBackup.button")}
            onClick={() => refs.unifiedSkills.current?.openRestoreFromBackup()}
          />
          <ActionButton
            icon={icon(FilePlus2)}
            label={t("skills.editor.new")}
            onClick={() => refs.unifiedSkills.current?.openCreate()}
          />
          <ActionButton
            icon={icon(FolderArchive)}
            label={t("skills.installFromZip.button")}
            onClick={() => refs.unifiedSkills.current?.openInstallFromZip()}
          />
          <ActionButton
            icon={icon(Download)}
            label={t("skills.import")}
            onClick={() => refs.unifiedSkills.current?.openImport()}
            className="relative"
            title={
              props.hasUnmanagedSkills
                ? t("skills.unmanagedAvailable")
                : undefined
            }
          >
            {props.hasUnmanagedSkills && (
              <span
                className="absolute top-1 right-1 h-2 w-2 rounded-full bg-green-500"
                aria-hidden="true"
              />
            )}
          </ActionButton>
          <ActionButton
            icon={icon(Search)}
            label={t("skills.discover")}
            onClick={props.onOpenSkillsDiscovery}
          />
        </>
      );
    case "skillsDiscovery":
      return (
        <>
          {getSkillsPageHeaderActions(props.skillsDiscoverySource).map(
            ({ key, labelKey, Icon, execute }) => (
              <ActionButton
                key={key}
                icon={<Icon className="w-4 h-4 mr-2" />}
                label={t(labelKey)}
                onClick={() => execute(refs.skillsPage.current)}
              />
            ),
          )}
        </>
      );
    case "providers":
      return <ProviderToolbar {...props} />;
    default:
      return null;
  }
}

function ProviderToolbar({
  navigate,
  activeApp,
  onSwitchApp,
  visibleApps,
  compact,
  hasSkillsSupport,
  hasSessionSupport,
  onOpenHermesWebUI,
  onAddProvider,
}: AppHeaderActionsProps) {
  const { t } = useTranslation();
  const navKey =
    activeApp === "openclaw" ||
    activeApp === "hermes" ||
    activeApp === "grokbuild"
      ? activeApp
      : "default";

  return (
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
            key={navKey}
            className="flex items-center gap-1"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.15 }}
          >
            {activeApp === "hermes" ? (
              <>
                <NavButton
                  icon={<Wrench className="w-4 h-4" />}
                  title={t("skills.manage")}
                  onClick={() => navigate("skills")}
                />
                <NavButton
                  icon={<Brain className="w-4 h-4" />}
                  title={t("hermes.memory.title")}
                  onClick={() => navigate("hermesMemory")}
                />
                <NavButton
                  icon={<LayoutDashboard className="w-4 h-4" />}
                  title={t("hermes.webui.open")}
                  onClick={onOpenHermesWebUI}
                />
                <NavButton
                  icon={<McpIcon size={16} />}
                  title={t("mcp.title")}
                  onClick={() => navigate("mcp")}
                />
              </>
            ) : activeApp === "openclaw" ? (
              <>
                <NavButton
                  icon={<FolderOpen className="w-4 h-4" />}
                  title={t("workspace.manage")}
                  onClick={() => navigate("workspace")}
                />
                <NavButton
                  icon={<KeyRound className="w-4 h-4" />}
                  title={t("openclaw.env.title")}
                  onClick={() => navigate("openclawEnv")}
                />
                <NavButton
                  icon={<Shield className="w-4 h-4" />}
                  title={t("openclaw.tools.title")}
                  onClick={() => navigate("openclawTools")}
                />
                <NavButton
                  icon={<Cpu className="w-4 h-4" />}
                  title={t("openclaw.agents.title")}
                  onClick={() => navigate("openclawAgents")}
                />
                <NavButton
                  icon={<History className="w-4 h-4" />}
                  title={t("sessionManager.title")}
                  onClick={() => navigate("sessions")}
                />
              </>
            ) : (
              <>
                <NavButton
                  icon={<Wrench className="flex-shrink-0 w-4 h-4" />}
                  title={t("skills.manage")}
                  onClick={() => navigate("skills")}
                  supported={hasSkillsSupport}
                />
                <NavButton
                  icon={<Book className="w-4 h-4" />}
                  title={t("prompts.manage")}
                  onClick={() => navigate("prompts")}
                />
                {["claude", "codex", "gemini", "opencode"].includes(
                  activeApp,
                ) && (
                  <NavButton
                    icon={<ShieldCheck className="w-4 h-4" />}
                    title={t("agentConfig.title")}
                    onClick={() => navigate("agentConfig")}
                  />
                )}
                <NavButton
                  icon={<History className="flex-shrink-0 w-4 h-4" />}
                  title={t("sessionManager.title")}
                  onClick={() => navigate("sessions")}
                  supported={hasSessionSupport}
                />
                <NavButton
                  icon={<McpIcon size={16} />}
                  title={t("mcp.title")}
                  onClick={() => navigate("mcp")}
                />
                <NavButton
                  icon={<Blocks className="w-4 h-4" />}
                  title={t("moreApps.title")}
                  onClick={() => navigate("moreApps")}
                />
              </>
            )}
          </motion.div>
        </AnimatePresence>
      </div>

      <Button
        aria-label={t("common.add")}
        onClick={onAddProvider}
        size="icon"
        className={`ml-2 ${ADD_ACTION_BUTTON}`}
      >
        <Plus className="w-5 h-5" />
      </Button>
    </>
  );
}
