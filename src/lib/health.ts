import type { ToolVersion } from "@/lib/api/bindings/misc";
import type { DoctorCheck, DoctorSeverity } from "@/lib/api/doctor";
import { isUpdateAvailable } from "@/lib/version";

/** 与 AboutSection 一致的工具列表 */
export const HEALTH_TOOL_NAMES = [
  "claude",
  "codex",
  "gemini",
  "grok",
  "opencode",
  "openclaw",
  "hermes",
] as const;

/** 工具更新检查间隔（PLAT-F5） */
export const TOOL_UPDATE_INTERVAL_MS = 24 * 60 * 60 * 1000;
export const TOOL_UPDATE_CHECKED_KEY = "cc-switch.toolUpdateCheckedAt";

/** 已安装且有新版本的工具名 */
export function outdatedTools(
  versions: readonly (ToolVersion | null | undefined)[],
): string[] {
  return versions
    .filter((v): v is ToolVersion => Boolean(v))
    .filter((v) => isUpdateAvailable(v.version, v.latest_version))
    .map((v) => v.name);
}

/** 距上次检查是否已满间隔（无记录或记录无效时视为到期） */
export function isToolCheckDue(
  lastCheckedAt: number | null,
  now: number,
  interval = TOOL_UPDATE_INTERVAL_MS,
): boolean {
  if (lastCheckedAt === null || !Number.isFinite(lastCheckedAt)) return true;
  if (lastCheckedAt > now) return true; // 时钟回拨
  return now - lastCheckedAt >= interval;
}

export function readLastToolCheck(): number | null {
  try {
    const raw = localStorage.getItem(TOOL_UPDATE_CHECKED_KEY);
    return raw ? Number(raw) : null;
  } catch {
    return null;
  }
}

export function writeLastToolCheck(at: number): void {
  try {
    localStorage.setItem(TOOL_UPDATE_CHECKED_KEY, String(at));
  } catch {
    // 存储不可用：下次启动会再检查一次
  }
}

export interface HealthSummary {
  level: DoctorSeverity;
  problems: number;
  toolUpdates: number;
}

/**
 * 托盘徽标的整体状态（PLAT-F3）：错误 → 红，警告 → 橙；
 * 无问题但有工具更新 → 蓝（info），否则绿。
 */
export function summarizeHealth(
  checks: readonly DoctorCheck[] | undefined,
  toolUpdates: number,
): HealthSummary {
  const list = checks ?? [];
  const problems = list.filter(
    (c) => c.severity === "warning" || c.severity === "error",
  ).length;
  let level: DoctorSeverity = "ok";
  if (list.some((c) => c.severity === "error")) level = "error";
  else if (problems > 0) level = "warning";
  else if (toolUpdates > 0) level = "info";
  return { level, problems, toolUpdates };
}

/** 打开某个应用的供应商列表（App 监听该窗口事件，detail 为应用 id） */
export const OPEN_APP_EVENT = "cc-switch:open-app";
