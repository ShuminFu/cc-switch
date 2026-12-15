import { useRef, type ReactNode, type RefObject } from "react";
import { motion, AnimatePresence } from "framer-motion";
import type { AppId } from "@/lib/api";
import { APP_CAPABILITIES } from "@/config/appConfig";
import type { View } from "@/hooks/useAppNavigation";
import { SettingsPage } from "@/components/settings/SettingsPage";
import UnifiedMcpPanel, {
  type UnifiedMcpPanelHandle,
} from "@/components/mcp/UnifiedMcpPanel";
import PromptPanel, {
  type PromptPanelHandle,
} from "@/components/prompts/PromptPanel";
import {
  SkillsPage,
  type SkillsPageHandle,
  type SkillsPageSource,
} from "@/components/skills/SkillsPage";
import UnifiedSkillsPanel, {
  type UnifiedSkillsPanelHandle,
} from "@/components/skills/UnifiedSkillsPanel";
import { AgentsPanel } from "@/components/agents/AgentsPanel";
import { UniversalProviderPanel } from "@/components/universal";
import { SessionManagerPage } from "@/components/sessions/SessionManagerPage";
import WorkspaceFilesPanel from "@/components/workspace/WorkspaceFilesPanel";
import EnvPanel from "@/components/openclaw/EnvPanel";
import ToolsPanel from "@/components/openclaw/ToolsPanel";
import AgentsDefaultsPanel from "@/components/openclaw/AgentsDefaultsPanel";
import HermesMemoryPanel from "@/components/hermes/HermesMemoryPanel";

/** Imperative handles of the panels whose actions live in the header toolbar. */
export interface AppPanelRefs {
  prompt: RefObject<PromptPanelHandle>;
  mcp: RefObject<UnifiedMcpPanelHandle>;
  skillsPage: RefObject<SkillsPageHandle>;
  unifiedSkills: RefObject<UnifiedSkillsPanelHandle>;
}

export function useAppPanelRefs(): AppPanelRefs {
  return {
    prompt: useRef<PromptPanelHandle>(null),
    mcp: useRef<UnifiedMcpPanelHandle>(null),
    skillsPage: useRef<SkillsPageHandle>(null),
    unifiedSkills: useRef<UnifiedSkillsPanelHandle>(null),
  };
}

interface AppViewContentProps {
  currentView: View;
  activeApp: AppId;
  panelRefs: AppPanelRefs;
  settingsDefaultTab: string;
  onClose: () => void;
  onImportSuccess: () => Promise<void>;
  onOpenSkillsDiscovery: () => void;
  onSkillsDiscoverySourceChange: (source: SkillsPageSource) => void;
  /** Rendered for the providers view. */
  providersView: ReactNode;
}

/** The body of the current view, cross-faded on view change. */
export function AppViewContent({
  currentView,
  activeApp,
  panelRefs,
  settingsDefaultTab,
  onClose,
  onImportSuccess,
  onOpenSkillsDiscovery,
  onSkillsDiscoverySourceChange,
  providersView,
}: AppViewContentProps) {
  const capabilities = APP_CAPABILITIES[activeApp];
  const sharedFeatureApp = capabilities.sharedFeatureApp;
  // Skills panels need an app that supports skills.
  const skillsApp: AppId = capabilities.skills ? sharedFeatureApp : "claude";

  const content = (() => {
    switch (currentView) {
      case "settings":
        return (
          <SettingsPage
            open={true}
            onOpenChange={onClose}
            onImportSuccess={onImportSuccess}
            defaultTab={settingsDefaultTab}
          />
        );
      case "prompts":
        return (
          // Keyed so a reload still pending for the previous app is dropped.
          <PromptPanel
            key={sharedFeatureApp}
            ref={panelRefs.prompt}
            open={true}
            onOpenChange={onClose}
            appId={sharedFeatureApp}
          />
        );
      case "hermesMemory":
        return <HermesMemoryPanel />;
      case "skills":
        return (
          <UnifiedSkillsPanel
            ref={panelRefs.unifiedSkills}
            onOpenDiscovery={onOpenSkillsDiscovery}
            currentApp={skillsApp}
          />
        );
      case "skillsDiscovery":
        return (
          <SkillsPage
            ref={panelRefs.skillsPage}
            initialApp={skillsApp}
            onSourceChange={onSkillsDiscoverySourceChange}
          />
        );
      case "mcp":
        return <UnifiedMcpPanel ref={panelRefs.mcp} onOpenChange={onClose} />;
      case "agents":
        return <AgentsPanel onOpenChange={onClose} />;
      case "universal":
        return (
          <div className="px-6 pt-4">
            <UniversalProviderPanel />
          </div>
        );
      case "sessions":
        return (
          <SessionManagerPage key={sharedFeatureApp} appId={sharedFeatureApp} />
        );
      case "workspace":
        return <WorkspaceFilesPanel />;
      case "openclawEnv":
        return <EnvPanel />;
      case "openclawTools":
        return <ToolsPanel />;
      case "openclawAgents":
        return <AgentsDefaultsPanel />;
      default:
        return providersView;
    }
  })();

  return (
    <AnimatePresence mode="wait">
      <motion.div
        key={currentView}
        className="flex-1 min-h-0"
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0 }}
        transition={{ duration: 0.2 }}
      >
        {content}
      </motion.div>
    </AnimatePresence>
  );
}
