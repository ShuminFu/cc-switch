import type { AppId } from "@/lib/api";
import type { VisibleApps } from "@/types";
import type { View } from "./views";

/** 持久化上次选中的应用 / 视图（AppSwitcher 写入应用，App 写入视图） */
export const LAST_APP_STORAGE_KEY = "cc-switch-last-app";
export const LAST_VIEW_STORAGE_KEY = "cc-switch-last-view";

/** 全部应用，同时也是界面上的显示顺序 */
export const APP_DISPLAY_ORDER: readonly AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

const VALID_VIEWS: readonly View[] = [
  "providers",
  "settings",
  "prompts",
  "skills",
  "skillsDiscovery",
  "mcp",
  "agents",
  "universal",
  "sessions",
  "workspace",
  "openclawEnv",
  "openclawTools",
  "openclawAgents",
  "hermesMemory",
];

/** 默认全部可见；必须是稳定引用（作为 effect 依赖） */
export const DEFAULT_VISIBLE_APPS: VisibleApps = {
  claude: true,
  "claude-desktop": true,
  codex: true,
  gemini: true,
  grokbuild: true,
  opencode: true,
  openclaw: true,
  hermes: true,
};

function readStorage(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

/** 启动时恢复上次的应用；无效或读取失败时回到 claude */
export function readInitialApp(): AppId {
  const saved = readStorage(LAST_APP_STORAGE_KEY) as AppId | null;
  return saved && APP_DISPLAY_ORDER.includes(saved) ? saved : "claude";
}

/** 启动时恢复上次的视图；无效或读取失败时回到供应商列表 */
export function readInitialView(): View {
  const saved = readStorage(LAST_VIEW_STORAGE_KEY) as View | null;
  return saved && VALID_VIEWS.includes(saved) ? saved : "providers";
}

export function persistView(view: View): void {
  try {
    localStorage.setItem(LAST_VIEW_STORAGE_KEY, view);
  } catch {
    // 存储不可用（隐私模式等）时忽略
  }
}

/**
 * 当前应用被设为隐藏时应切换到的应用：按显示顺序的第一个可见应用。
 * 当前应用可见、或全部隐藏（不要回退到同样隐藏的应用）时返回 null。
 */
export function fallbackVisibleApp(
  visibleApps: VisibleApps,
  activeApp: AppId,
): AppId | null {
  if (visibleApps[activeApp]) return null;
  const first = APP_DISPLAY_ORDER.find((app) => visibleApps[app]);
  return first && first !== activeApp ? first : null;
}

/** 会话管理支持的应用（Claude Desktop 共用 Claude 的功能入口，故传入的是共享应用） */
const SESSION_APPS: ReadonlySet<AppId> = new Set([
  "claude",
  "codex",
  "grokbuild",
  "opencode",
  "openclaw",
  "gemini",
  "hermes",
]);

export const supportsSessions = (sharedFeatureApp: AppId): boolean =>
  SESSION_APPS.has(sharedFeatureApp);
