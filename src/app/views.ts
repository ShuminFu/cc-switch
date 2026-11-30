import type { TFunction } from "i18next";

/** App 顶层视图（REF-20：从 App.tsx 抽出，便于路由与标题逻辑单测） */
export type View =
  | "providers"
  | "settings"
  | "prompts"
  | "skills"
  | "skillsDiscovery"
  | "mcp"
  | "agents"
  | "universal"
  | "sessions"
  | "workspace"
  | "openclawEnv"
  | "openclawTools"
  | "openclawAgents"
  | "hermesMemory";

/** 在 OpenClaw 应用下需要显示配置健康告警的视图 */
const OPENCLAW_HEALTH_VIEWS: ReadonlySet<View> = new Set([
  "providers",
  "workspace",
  "sessions",
  "openclawEnv",
  "openclawTools",
  "openclawAgents",
]);

export const showsOpenClawHealth = (view: View): boolean =>
  OPENCLAW_HEALTH_VIEWS.has(view);

/** 返回按钮的目标视图：技能发现返回技能页，其余回到供应商列表 */
export const backTarget = (view: View): View =>
  view === "skillsDiscovery" ? "skills" : "providers";

/** 子视图标题；`providers` 没有标题（显示品牌头部） */
export function viewTitle(
  view: View,
  t: TFunction,
  sharedFeatureApp: string,
): string | null {
  switch (view) {
    case "providers":
      return null;
    case "settings":
      return t("settings.title");
    case "prompts":
      return t("prompts.title", { appName: t(`apps.${sharedFeatureApp}`) });
    case "skills":
    case "skillsDiscovery":
      return t("skills.title");
    case "mcp":
      return t("mcp.unifiedPanel.title");
    case "agents":
      return t("agents.title");
    case "universal":
      return t("universalProvider.title", { defaultValue: "统一供应商" });
    case "sessions":
      return t("sessionManager.title");
    case "workspace":
      return t("workspace.title");
    case "openclawEnv":
      return t("openclaw.env.title");
    case "openclawTools":
      return t("openclaw.tools.title");
    case "openclawAgents":
      return t("openclaw.agents.title");
    case "hermesMemory":
      return t("hermes.memory.title");
  }
}
