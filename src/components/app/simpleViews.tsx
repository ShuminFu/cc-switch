import { lazy, type ReactNode } from "react";
import type { AppId } from "@/lib/api";
import type { View } from "@/hooks/useAppNavigation";
import { UniversalProviderPanel } from "@/components/universal";
import EnvPanel from "@/components/openclaw/EnvPanel";
import ToolsPanel from "@/components/openclaw/ToolsPanel";
import AgentsDefaultsPanel from "@/components/openclaw/AgentsDefaultsPanel";

// PERF-01：重量级视图按需加载（会话管理 / 用量脚本编辑器 / 工作区）
export const UsageScriptModal = lazy(
  () => import("@/components/UsageScriptModal"),
);
const SessionManagerPage = lazy(() =>
  import("@/components/sessions/SessionManagerPage").then((m) => ({
    default: m.SessionManagerPage,
  })),
);
const WorkspaceFilesPanel = lazy(
  () => import("@/components/workspace/WorkspaceFilesPanel"),
);
const HermesMemoryPanel = lazy(
  () => import("@/components/hermes/HermesMemoryPanel"),
);

/**
 * REF-14: views that need nothing from App but the shared-feature app.
 * Views with handles / callbacks stay in App's view registry.
 */
export const SIMPLE_VIEWS: Partial<
  Record<View, (sharedFeatureApp: AppId) => ReactNode>
> = {
  hermesMemory: () => <HermesMemoryPanel />,
  universal: () => (
    <div className="px-6 pt-4">
      <UniversalProviderPanel />
    </div>
  ),
  sessions: (app) => <SessionManagerPage key={app} appId={app} />,
  workspace: () => <WorkspaceFilesPanel />,
  openclawEnv: () => <EnvPanel />,
  openclawTools: () => <ToolsPanel />,
  openclawAgents: () => <AgentsDefaultsPanel />,
};
