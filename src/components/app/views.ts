/**
 * View metadata for the app shell (FE-03).
 *
 * This module is intentionally free of React components so that the
 * navigation hook (and its tests) can use it without pulling in any of the
 * lazily loaded view chunks. The components live in `viewRegistry.tsx`.
 */

export const VIEW_IDS = [
  "providers",
  "home",
  "settings",
  "prompts",
  "skills",
  "skillsDiscovery",
  "mcp",
  "universal",
  "sessions",
  "workspace",
  "openclawEnv",
  "openclawTools",
  "openclawAgents",
  "hermesMemory",
  "moreApps",
  "agentConfig",
] as const;

export type View = (typeof VIEW_IDS)[number];

export const DEFAULT_VIEW: View = "providers";

export interface ViewMeta {
  /** i18n key for the header title (the default view shows the logo instead). */
  titleKey?: string;
  /** Where "back" (header button or Escape) leads. Defaults to `providers`. */
  parent?: View;
}

export const VIEW_META: Record<View, ViewMeta> = {
  providers: {},
  home: { titleKey: "home.title" },
  settings: { titleKey: "settings.title" },
  prompts: { titleKey: "prompts.title" },
  skills: { titleKey: "skills.title" },
  skillsDiscovery: { titleKey: "skills.title", parent: "skills" },
  mcp: { titleKey: "mcp.unifiedPanel.title" },
  universal: { titleKey: "universalProvider.title" },
  sessions: { titleKey: "sessionManager.title" },
  workspace: { titleKey: "workspace.title" },
  openclawEnv: { titleKey: "openclaw.env.title" },
  openclawTools: { titleKey: "openclaw.tools.title" },
  openclawAgents: { titleKey: "openclaw.agents.title" },
  hermesMemory: { titleKey: "hermes.memory.title" },
  moreApps: { titleKey: "moreApps.title" },
  agentConfig: { titleKey: "agentConfig.title" },
};

export function isView(value: unknown): value is View {
  return (
    typeof value === "string" && (VIEW_IDS as readonly string[]).includes(value)
  );
}

export function getParentView(view: View): View {
  return VIEW_META[view].parent ?? DEFAULT_VIEW;
}

export interface ViewAvailabilityContext {
  activeApp: string;
  hasSkillsSupport: boolean;
  hasSessionSupport: boolean;
}

/**
 * Whether a view is reachable for the active app, mirroring the header
 * navigation (used by the command palette, UX-01).
 */
export function isViewAvailable(
  view: View,
  { activeApp, hasSkillsSupport, hasSessionSupport }: ViewAvailabilityContext,
): boolean {
  switch (view) {
    case "skills":
    case "skillsDiscovery":
      return hasSkillsSupport;
    case "sessions":
      return hasSessionSupport;
    case "prompts":
      return activeApp !== "openclaw" && activeApp !== "hermes";
    case "workspace":
    case "openclawEnv":
    case "openclawTools":
    case "openclawAgents":
      return activeApp === "openclaw";
    case "hermesMemory":
      return activeApp === "hermes";
    case "agentConfig":
      return ["claude", "codex", "gemini", "opencode"].includes(activeApp);
    default:
      return true;
  }
}
