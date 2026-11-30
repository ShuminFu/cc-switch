import type { ReactNode } from "react";
import { motion, AnimatePresence } from "framer-motion";
import type { AppId } from "@/lib/api";
import { SettingsPage } from "@/components/settings/SettingsPage";
import PromptPanel from "@/components/prompts/PromptPanel";
import UnifiedMcpPanel from "@/components/mcp/UnifiedMcpPanel";
import {
  SkillsPage,
  type SkillsPageSource,
} from "@/components/skills/SkillsPage";
import UnifiedSkillsPanel from "@/components/skills/UnifiedSkillsPanel";
import { AgentsPanel } from "@/components/agents/AgentsPanel";
import { UniversalProviderPanel } from "@/components/universal";
import { SessionManagerPage } from "@/components/sessions/SessionManagerPage";
import WorkspaceFilesPanel from "@/components/workspace/WorkspaceFilesPanel";
import EnvPanel from "@/components/openclaw/EnvPanel";
import ToolsPanel from "@/components/openclaw/ToolsPanel";
import AgentsDefaultsPanel from "@/components/openclaw/AgentsDefaultsPanel";
import HermesMemoryPanel from "@/components/hermes/HermesMemoryPanel";
import { ErrorBoundary } from "@/components/ErrorBoundary";
import type { AppPanelRefs, View } from "./types";

export interface AppViewRouterProps {
  currentView: View;
  setCurrentView: (view: View) => void;
  sharedFeatureApp: AppId;
  settingsDefaultTab: string;
  panelRefs: AppPanelRefs;
  handleImportSuccess: () => Promise<void>;
  handleOpenSkillsDiscovery: () => void;
  setSkillsDiscoverySource: (source: SkillsPageSource) => void;
  /** Rendered for the default "providers" view. */
  providerList: ReactNode;
}

/** Renders the page for the current view (extracted from App.tsx, CCS-213). */
export function AppViewRouter({
  currentView,
  setCurrentView,
  sharedFeatureApp,
  settingsDefaultTab,
  panelRefs: {
    promptPanelRef,
    mcpPanelRef,
    skillsPageRef,
    unifiedSkillsPanelRef,
  },
  handleImportSuccess,
  handleOpenSkillsDiscovery,
  setSkillsDiscoverySource,
  providerList,
}: AppViewRouterProps) {
  const content = (() => {
    switch (currentView) {
      case "settings":
        return (
          <SettingsPage
            open={true}
            onOpenChange={() => setCurrentView("providers")}
            onImportSuccess={handleImportSuccess}
            defaultTab={settingsDefaultTab}
          />
        );
      case "prompts":
        return (
          <PromptPanel
            ref={promptPanelRef}
            open={true}
            onOpenChange={() => setCurrentView("providers")}
            appId={sharedFeatureApp}
          />
        );
      case "hermesMemory":
        return <HermesMemoryPanel />;
      case "skills":
        return (
          <UnifiedSkillsPanel
            ref={unifiedSkillsPanelRef}
            onOpenDiscovery={handleOpenSkillsDiscovery}
            currentApp={
              sharedFeatureApp === "openclaw" ? "claude" : sharedFeatureApp
            }
          />
        );
      case "skillsDiscovery":
        return (
          <SkillsPage
            ref={skillsPageRef}
            initialApp={
              sharedFeatureApp === "openclaw" ? "claude" : sharedFeatureApp
            }
            onSourceChange={setSkillsDiscoverySource}
          />
        );
      case "mcp":
        return (
          <UnifiedMcpPanel
            ref={mcpPanelRef}
            onOpenChange={() => setCurrentView("providers")}
          />
        );
      case "agents":
        return <AgentsPanel onOpenChange={() => setCurrentView("providers")} />;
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
        return providerList;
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
        {/* One boundary per view (CCS-526): a render error in a page keeps the
            header/navigation working; switching views resets it. */}
        <ErrorBoundary key={currentView} scope="view" name={currentView}>
          {content}
        </ErrorBoundary>
      </motion.div>
    </AnimatePresence>
  );
}
