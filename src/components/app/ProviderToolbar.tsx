import type { ReactNode } from "react";
import { IconButton } from "@/components/ui/icon-button";
import { useTranslation } from "react-i18next";
import { AnimatePresence, motion } from "framer-motion";
import {
  Book,
  Brain,
  Cpu,
  FolderOpen,
  History,
  KeyRound,
  LayoutDashboard,
  Plus,
  Shield,
  Wrench,
} from "lucide-react";
import type { AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import { cn } from "@/lib/utils";
import { AppSwitcher } from "@/components/AppSwitcher";
import { McpIcon } from "@/components/BrandIcons";
import { Button } from "@/components/ui/button";
import { SESSION_APPS, type View } from "@/hooks/useAppNavigation";

const ADD_BUTTON_CLASS =
  "bg-orange-500 hover:bg-orange-600 dark:bg-orange-500 dark:hover:bg-orange-600 text-white shadow-lg shadow-orange-500/30 dark:shadow-orange-500/40 rounded-full w-8 h-8";

const NAV_BUTTON_CLASS =
  "text-muted-foreground hover:text-foreground hover:bg-black/5 dark:hover:bg-white/5";

/** Collapses a quick-nav button the current app does not support. */
const collapsible = (supported: boolean) =>
  cn(
    NAV_BUTTON_CLASS,
    "transition-all duration-200 ease-in-out overflow-hidden",
    supported
      ? "opacity-100 w-8 scale-100 px-2"
      : "opacity-0 w-0 scale-75 pointer-events-none px-0 -ml-1",
  );

function NavButton({
  title,
  onClick,
  className = cn(NAV_BUTTON_CLASS, "w-8 px-2"),
  children,
}: {
  title: string;
  onClick: () => void;
  className?: string;
  children: ReactNode;
}) {
  return (
    <Button
      variant="ghost"
      size="sm"
      onClick={onClick}
      className={className}
      title={title}
    >
      {children}
    </Button>
  );
}

interface ProviderToolbarProps {
  activeApp: AppId;
  /** Claude Desktop shares Claude's prompts / skills / sessions. */
  sharedFeatureApp: AppId;
  onSwitchApp: (app: AppId) => void;
  visibleApps: VisibleApps;
  compact: boolean;
  onNavigate: (view: View) => void;
  onOpenHermesWebUI: () => void;
  onAddProvider: () => void;
}

/** REF-14: app switcher, per-app quick navigation and the add button. */
export function ProviderToolbar({
  activeApp,
  sharedFeatureApp,
  onSwitchApp,
  visibleApps,
  compact,
  onNavigate,
  onOpenHermesWebUI,
  onAddProvider,
}: ProviderToolbarProps) {
  const { t } = useTranslation();
  const hasSkillsSupport = sharedFeatureApp !== "openclaw";
  const hasSessionSupport = SESSION_APPS.has(sharedFeatureApp);
  const navGroup =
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
            key={navGroup}
            className="flex items-center gap-1"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.15 }}
          >
            {activeApp === "hermes" ? (
              <>
                <NavButton
                  title={t("skills.manage")}
                  onClick={() => onNavigate("skills")}
                >
                  <Wrench className="w-4 h-4" />
                </NavButton>
                <NavButton
                  title={t("hermes.memory.title")}
                  onClick={() => onNavigate("hermesMemory")}
                >
                  <Brain className="w-4 h-4" />
                </NavButton>
                <NavButton
                  title={t("hermes.webui.open")}
                  onClick={onOpenHermesWebUI}
                >
                  <LayoutDashboard className="w-4 h-4" />
                </NavButton>
                <NavButton
                  title={t("mcp.title")}
                  onClick={() => onNavigate("mcp")}
                >
                  <McpIcon size={16} />
                </NavButton>
              </>
            ) : activeApp === "openclaw" ? (
              <>
                <NavButton
                  title={t("workspace.manage")}
                  onClick={() => onNavigate("workspace")}
                >
                  <FolderOpen className="w-4 h-4" />
                </NavButton>
                <NavButton
                  title={t("openclaw.env.title")}
                  onClick={() => onNavigate("openclawEnv")}
                >
                  <KeyRound className="w-4 h-4" />
                </NavButton>
                <NavButton
                  title={t("openclaw.tools.title")}
                  onClick={() => onNavigate("openclawTools")}
                >
                  <Shield className="w-4 h-4" />
                </NavButton>
                <NavButton
                  title={t("openclaw.agents.title")}
                  onClick={() => onNavigate("openclawAgents")}
                >
                  <Cpu className="w-4 h-4" />
                </NavButton>
                <NavButton
                  title={t("sessionManager.title")}
                  onClick={() => onNavigate("sessions")}
                >
                  <History className="w-4 h-4" />
                </NavButton>
              </>
            ) : (
              <>
                <NavButton
                  title={t("skills.manage")}
                  onClick={() => onNavigate("skills")}
                  className={collapsible(hasSkillsSupport)}
                >
                  <Wrench className="shrink-0 w-4 h-4" />
                </NavButton>
                <NavButton
                  title={t("prompts.manage")}
                  onClick={() => onNavigate("prompts")}
                >
                  <Book className="w-4 h-4" />
                </NavButton>
                <NavButton
                  title={t("sessionManager.title")}
                  onClick={() => onNavigate("sessions")}
                  className={collapsible(hasSessionSupport)}
                >
                  <History className="shrink-0 w-4 h-4" />
                </NavButton>
                <NavButton
                  title={t("mcp.title")}
                  onClick={() => onNavigate("mcp")}
                >
                  <McpIcon size={16} />
                </NavButton>
              </>
            )}
          </motion.div>
        </AnimatePresence>
      </div>

      <IconButton
        label={t("provider.addProvider")}
        onClick={onAddProvider}
        className={`ml-2 ${ADD_BUTTON_CLASS}`}
      >
        <Plus className="w-5 h-5" />
      </IconButton>
    </>
  );
}
