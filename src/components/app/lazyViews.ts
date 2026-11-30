import { lazy } from "react";

// PERF-01: views and dialogs that are not on screen at startup (provider
// forms + CodeMirror, settings, MCP, prompts, skills) load on demand.
export const AddProviderDialog = lazy(() =>
  import("@/components/providers/AddProviderDialog").then((m) => ({
    default: m.AddProviderDialog,
  })),
);
export const EditProviderDialog = lazy(() =>
  import("@/components/providers/EditProviderDialog").then((m) => ({
    default: m.EditProviderDialog,
  })),
);
export const SettingsPage = lazy(() =>
  import("@/components/settings/SettingsPage").then((m) => ({
    default: m.SettingsPage,
  })),
);
export const UnifiedMcpPanel = lazy(
  () => import("@/components/mcp/UnifiedMcpPanel"),
);
export const PromptPanel = lazy(
  () => import("@/components/prompts/PromptPanel"),
);
export const SkillsPage = lazy(() =>
  import("@/components/skills/SkillsPage").then((m) => ({
    default: m.SkillsPage,
  })),
);
export const UnifiedSkillsPanel = lazy(
  () => import("@/components/skills/UnifiedSkillsPanel"),
);
