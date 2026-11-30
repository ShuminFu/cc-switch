import type { RefObject } from "react";
import type { PromptPanelHandle } from "@/components/prompts/PromptPanel";
import type { UnifiedMcpPanelHandle } from "@/components/mcp/UnifiedMcpPanel";
import type { SkillsPageHandle } from "@/components/skills/skillsPageHeader";
import type { UnifiedSkillsPanelHandle } from "@/components/skills/UnifiedSkillsPanel";

export type View =
  | "providers"
  | "settings"
  | "prompts"
  | "skills"
  | "skillsDiscovery"
  | "mcp"
  | "universal"
  | "sessions"
  | "workspace"
  | "openclawEnv"
  | "openclawTools"
  | "openclawAgents"
  | "hermesMemory"
  | "health";

export const HEADER_HEIGHT = 64; // px
/** Header height in the compact density (CCS-731). */
export const COMPACT_HEADER_HEIGHT = 52; // px

export const getHeaderHeight = (density: "comfortable" | "compact") =>
  density === "compact" ? COMPACT_HEADER_HEIGHT : HEADER_HEIGHT;

/** Imperative handles of the panels whose actions live in the header. */
export interface AppPanelRefs {
  promptPanelRef: RefObject<PromptPanelHandle>;
  mcpPanelRef: RefObject<UnifiedMcpPanelHandle>;
  skillsPageRef: RefObject<SkillsPageHandle>;
  unifiedSkillsPanelRef: RefObject<UnifiedSkillsPanelHandle>;
}

export const VIEW_STORAGE_KEY = "cc-switch-last-view";
const VALID_VIEWS: View[] = [
  "providers",
  "settings",
  "prompts",
  "skills",
  "skillsDiscovery",
  "mcp",
  // "agents" was a routable "Coming Soon" placeholder; hidden until the
  // feature exists (CCS-530). A stored "agents" view falls back to providers.
  "universal",
  "sessions",
  "workspace",
  "openclawEnv",
  "openclawTools",
  "openclawAgents",
  "hermesMemory",
  "health",
];

export const getInitialView = (): View => {
  const saved = localStorage.getItem(VIEW_STORAGE_KEY) as View | null;
  if (saved && VALID_VIEWS.includes(saved)) {
    return saved;
  }
  return "providers";
};
