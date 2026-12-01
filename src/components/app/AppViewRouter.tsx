import { Suspense, type ReactNode } from "react";
import { lazyView } from "@/i18n/lazyView";
import { m, AnimatePresence } from "framer-motion";
import type { AppId } from "@/lib/api";
import type { SkillsPageSource } from "@/components/skills/skillsPageHeader";
import { ViewSkeleton } from "@/components/ui/skeleton";

// CCS-529: every page except the provider list is loaded on demand, so the
// editors, charts and panels they pull in stay out of the startup chunk.
const SettingsPage = lazyView(() =>
  import("@/components/settings/SettingsPage").then((m) => ({
    default: m.SettingsPage,
  })),
);
const PromptPanel = lazyView(() => import("@/components/prompts/PromptPanel"));
const UnifiedMcpPanel = lazyView(
  () => import("@/components/mcp/UnifiedMcpPanel"),
);
const SkillsPage = lazyView(() =>
  import("@/components/skills/SkillsPage").then((m) => ({
    default: m.SkillsPage,
  })),
);
const UnifiedSkillsPanel = lazyView(
  () => import("@/components/skills/UnifiedSkillsPanel"),
);
const UniversalProviderPanel = lazyView(() =>
  import("@/components/universal").then((m) => ({
    default: m.UniversalProviderPanel,
  })),
);
const SessionManagerPage = lazyView(() =>
  import("@/components/sessions/SessionManagerPage").then((m) => ({
    default: m.SessionManagerPage,
  })),
);
const WorkspaceFilesPanel = lazyView(
  () => import("@/components/workspace/WorkspaceFilesPanel"),
);
const EnvPanel = lazyView(() => import("@/components/openclaw/EnvPanel"));
const ToolsPanel = lazyView(() => import("@/components/openclaw/ToolsPanel"));
const AgentsDefaultsPanel = lazyView(
  () => import("@/components/openclaw/AgentsDefaultsPanel"),
);
const HermesMemoryPanel = lazyView(
  () => import("@/components/hermes/HermesMemoryPanel"),
);
// The dashboard and its copy (feature locale) load on first use.
const ProviderHealthDashboard = lazyView(() =>
  import("@/i18n/featureLocales").then(({ withFeatureLocale }) =>
    withFeatureLocale(
      "healthDashboard",
      () => import("@/components/health/ProviderHealthDashboard"),
    )(),
  ),
);
import { ErrorBoundary } from "@/components/ErrorBoundary";
import type { AppPanelRefs, View } from "./types";

export interface AppViewRouterProps {
  currentView: View;
  setCurrentView: (view: View) => void;
  sharedFeatureApp: AppId;
  settingsDefaultTab: string;
  /** Setting to reveal in the settings page (CCS-736). */
  settingsAnchor?: { id: string; request: number };
  /** Session to select when the session manager opens (CCS-726). */
  focusSessionKey?: string;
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
  settingsAnchor,
  focusSessionKey,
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
            anchor={settingsAnchor?.id}
            anchorRequest={settingsAnchor?.request}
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
      case "universal":
        return (
          <div className="px-6 pt-4">
            <UniversalProviderPanel />
          </div>
        );

      case "sessions":
        return (
          <SessionManagerPage
            key={`${sharedFeatureApp}:${focusSessionKey ?? ""}`}
            appId={sharedFeatureApp}
            initialSessionKey={focusSessionKey}
          />
        );
      case "workspace":
        return <WorkspaceFilesPanel />;
      case "openclawEnv":
        return <EnvPanel />;
      case "openclawTools":
        return <ToolsPanel />;
      case "openclawAgents":
        return <AgentsDefaultsPanel />;
      case "health":
        return (
          <div className="pt-4">
            <ProviderHealthDashboard />
          </div>
        );
      default:
        return providerList;
    }
  })();

  return (
    <AnimatePresence mode="wait">
      <m.div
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
          <Suspense fallback={<ViewSkeleton />}>{content}</Suspense>
        </ErrorBoundary>
      </m.div>
    </AnimatePresence>
  );
}
