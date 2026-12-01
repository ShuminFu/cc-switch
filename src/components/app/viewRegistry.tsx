import { lazy, type ReactNode, type RefObject } from "react";
import type { AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import type { PromptPanelHandle } from "@/components/prompts/PromptPanel";
import type { UnifiedMcpPanelHandle } from "@/components/mcp/UnifiedMcpPanel";
import type { UnifiedSkillsPanelHandle } from "@/components/skills/UnifiedSkillsPanel";
import {
  SkillsPage,
  type SkillsPageHandle,
  type SkillsPageSource,
} from "@/components/skills/SkillsPage";
import type { View } from "./views";

// FE-03: non-default views are code-split and loaded on first use.
const SettingsPage = lazy(() =>
  import("@/components/settings/SettingsPage").then((m) => ({
    default: m.SettingsPage,
  })),
);
const UnifiedMcpPanel = lazy(() => import("@/components/mcp/UnifiedMcpPanel"));
const PromptPanel = lazy(() => import("@/components/prompts/PromptPanel"));
const UnifiedSkillsPanel = lazy(
  () => import("@/components/skills/UnifiedSkillsPanel"),
);
const UniversalProviderPanel = lazy(() =>
  import("@/components/universal/UniversalProviderPanel").then((m) => ({
    default: m.UniversalProviderPanel,
  })),
);
const SessionManagerPage = lazy(() =>
  import("@/components/sessions/SessionManagerPage").then((m) => ({
    default: m.SessionManagerPage,
  })),
);
const WorkspaceFilesPanel = lazy(
  () => import("@/components/workspace/WorkspaceFilesPanel"),
);
const EnvPanel = lazy(() => import("@/components/openclaw/EnvPanel"));
const ToolsPanel = lazy(() => import("@/components/openclaw/ToolsPanel"));
const AgentsDefaultsPanel = lazy(
  () => import("@/components/openclaw/AgentsDefaultsPanel"),
);
const MoreAppsPage = lazy(() =>
  import("@/components/moreApps/MoreAppsPage").then((m) => ({
    default: m.MoreAppsPage,
  })),
);
const AgentConfigPage = lazy(
  () => import("@/components/agentConfig/AgentConfigPage"),
);
const HomeView = lazy(() => import("@/components/home/HomeView"));
const HermesMemoryPanel = lazy(
  () => import("@/components/hermes/HermesMemoryPanel"),
);

/** Handles that header actions use to drive the active panel. */
export interface ViewPanelRefs {
  prompt: RefObject<PromptPanelHandle>;
  mcp: RefObject<UnifiedMcpPanelHandle>;
  skillsPage: RefObject<SkillsPageHandle>;
  unifiedSkills: RefObject<UnifiedSkillsPanelHandle>;
}

export interface ViewRenderContext {
  /** Active app with Claude Desktop folded into Claude for shared features. */
  sharedFeatureApp: AppId;
  settingsDefaultTab: string;
  refs: ViewPanelRefs;
  goHome: () => void;
  /** AX-05: the home overview links into other views and settings tabs. */
  navigate: (view: View) => void;
  openSettings: (tab: string) => void;
  switchApp: (app: AppId) => void;
  visibleApps: VisibleApps;
  onImportSuccess: () => Promise<void>;
  onOpenSkillsDiscovery: () => void;
  onSkillsDiscoverySourceChange: (source: SkillsPageSource) => void;
}

type ViewRenderer = (ctx: ViewRenderContext) => ReactNode;

/** Skills have no OpenClaw flavour; fall back to Claude's. */
const skillsApp = (app: AppId): AppId => (app === "openclaw" ? "claude" : app);

/**
 * Components for every non-default view. The default `providers` view is
 * rendered by the shell itself (`ProviderListView`), since it is part of the
 * main chunk and needs most of the shell's state.
 */
export const VIEW_RENDERERS: Record<
  Exclude<View, "providers">,
  ViewRenderer
> = {
  home: (ctx) => (
    <HomeView
      visibleApps={ctx.visibleApps}
      navigate={ctx.navigate}
      openSettings={ctx.openSettings}
      switchApp={ctx.switchApp}
    />
  ),
  settings: (ctx) => (
    <SettingsPage
      open={true}
      onOpenChange={ctx.goHome}
      onImportSuccess={ctx.onImportSuccess}
      defaultTab={ctx.settingsDefaultTab}
    />
  ),
  prompts: (ctx) => (
    <PromptPanel
      ref={ctx.refs.prompt}
      open={true}
      onOpenChange={ctx.goHome}
      appId={ctx.sharedFeatureApp}
    />
  ),
  hermesMemory: () => <HermesMemoryPanel />,
  moreApps: () => <MoreAppsPage />,
  agentConfig: (ctx) => <AgentConfigPage appId={ctx.sharedFeatureApp} />,
  skills: (ctx) => (
    <UnifiedSkillsPanel
      ref={ctx.refs.unifiedSkills}
      onOpenDiscovery={ctx.onOpenSkillsDiscovery}
      currentApp={skillsApp(ctx.sharedFeatureApp)}
    />
  ),
  skillsDiscovery: (ctx) => (
    <SkillsPage
      ref={ctx.refs.skillsPage}
      initialApp={skillsApp(ctx.sharedFeatureApp)}
      onSourceChange={ctx.onSkillsDiscoverySourceChange}
    />
  ),
  mcp: (ctx) => (
    <UnifiedMcpPanel ref={ctx.refs.mcp} onOpenChange={ctx.goHome} />
  ),
  universal: () => (
    <div className="px-6 pt-4">
      <UniversalProviderPanel />
    </div>
  ),
  sessions: (ctx) => (
    <SessionManagerPage
      key={ctx.sharedFeatureApp}
      appId={ctx.sharedFeatureApp}
    />
  ),
  workspace: () => <WorkspaceFilesPanel />,
  openclawEnv: () => <EnvPanel />,
  openclawTools: () => <ToolsPanel />,
  openclawAgents: () => <AgentsDefaultsPanel />,
};

/** Placeholder while a lazily loaded view is fetched. */
export function ViewLoadingFallback() {
  return (
    <div
      className="flex flex-1 items-center justify-center py-16"
      role="status"
      aria-live="polite"
    >
      <div className="h-6 w-6 animate-spin rounded-full border-2 border-muted-foreground/30 border-t-muted-foreground" />
    </div>
  );
}
