import { lazy, type ReactNode, type RefObject } from "react";
import { motion, AnimatePresence } from "framer-motion";
import type { AppId } from "@/lib/api";
import {
  SkillsPage,
  type SkillsPageHandle,
  type SkillsPageSource,
} from "@/components/skills/SkillsPage";
import type { PromptPanelHandle } from "@/components/prompts/PromptPanel";
import type { UnifiedMcpPanelHandle } from "@/components/mcp/UnifiedMcpPanel";
import type { UnifiedSkillsPanelHandle } from "@/components/skills/UnifiedSkillsPanel";
import type { SettingsTab } from "./HeaderTitle";
import type { View } from "./views";

// 次要视图按需加载，缩小首屏主包（PERF-01）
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
const AgentsPanel = lazy(() =>
  import("@/components/agents/AgentsPanel").then((m) => ({
    default: m.AgentsPanel,
  })),
);
const UniversalProviderPanel = lazy(() =>
  import("@/components/universal").then((m) => ({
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
const HermesMemoryPanel = lazy(
  () => import("@/components/hermes/HermesMemoryPanel"),
);

interface ViewRouterProps {
  currentView: View;
  sharedFeatureApp: AppId;
  settingsDefaultTab: SettingsTab;
  promptPanelRef: RefObject<PromptPanelHandle>;
  mcpPanelRef: RefObject<UnifiedMcpPanelHandle>;
  unifiedSkillsPanelRef: RefObject<UnifiedSkillsPanelHandle>;
  skillsPageRef: RefObject<SkillsPageHandle>;
  /** 关闭二级视图，回到供应商列表 */
  onClose: () => void;
  onImportSuccess: () => void | Promise<void>;
  onOpenSkillsDiscovery: () => void;
  onSkillsSourceChange: (source: SkillsPageSource) => void;
  /** 供应商列表视图（依赖大量 App 状态，由 App 构造后传入） */
  providersView: ReactNode;
}

/** 主内容区视图路由与切换动画（REF-20：自 App.tsx 的 renderContent 拆出） */
export function ViewRouter({
  currentView,
  sharedFeatureApp,
  settingsDefaultTab,
  promptPanelRef,
  mcpPanelRef,
  unifiedSkillsPanelRef,
  skillsPageRef,
  onClose,
  onImportSuccess,
  onOpenSkillsDiscovery,
  onSkillsSourceChange,
  providersView,
}: ViewRouterProps) {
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
          <PromptPanel
            ref={promptPanelRef}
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
            ref={unifiedSkillsPanelRef}
            onOpenDiscovery={onOpenSkillsDiscovery}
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
            onSourceChange={onSkillsSourceChange}
          />
        );
      case "mcp":
        return <UnifiedMcpPanel ref={mcpPanelRef} onOpenChange={onClose} />;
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
