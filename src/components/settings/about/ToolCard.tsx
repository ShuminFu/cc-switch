import { useTranslation } from "react-i18next";
import { motion } from "framer-motion";
import {
  AlertCircle,
  ArrowUpCircle,
  CheckCircle2,
  Download,
  Loader2,
  Terminal,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { ToolInstallation } from "@/lib/api/settings";
import { APP_ICON_MAP } from "@/config/appConfig";
import { isUpdateAvailable } from "@/lib/version";
import { ToolInstallRow } from "../ToolInstallRow";
import {
  ENV_BADGE_CONFIG,
  TOOL_APP_IDS,
  TOOL_DISPLAY_NAMES,
  WSL_SHELL_FLAG_OPTIONS,
  WSL_SHELL_OPTIONS,
  type ToolLifecycleAction,
  type ToolName,
  type ToolVersion,
  type WslShellPreference,
} from "./toolMeta";

interface ToolCardProps {
  toolName: ToolName;
  index: number;
  tool: ToolVersion | undefined;
  /** This tool's probe is in flight. */
  isLoading: boolean;
  isAnyBusy: boolean;
  runningAction: ToolLifecycleAction | undefined;
  conflicts: ToolInstallation[] | undefined;
  wslShell: WslShellPreference | undefined;
  onShellChange: (toolName: ToolName, value: string) => void;
  onShellFlagChange: (toolName: ToolName, value: string) => void;
  onRunAction: (toolName: ToolName, action: ToolLifecycleAction) => void;
}

/** Installed / latest version of one CLI tool with its install or update action. */
export function ToolCard({
  toolName,
  index,
  tool,
  isLoading,
  isAnyBusy,
  runningAction,
  conflicts,
  wslShell,
  onShellChange,
  onShellFlagChange,
  onRunAction,
}: ToolCardProps) {
  const { t } = useTranslation();
  const appConfig = APP_ICON_MAP[TOOL_APP_IDS[toolName]];
  const displayName = TOOL_DISPLAY_NAMES[toolName];
  // 单卡片 loading 用「结果是否已到」而非「整批是否结束」驱动，实现渐进式刷新：
  //   - loadingTools[t]：本工具探测在途（首次加载或单工具刷新）；
  //   - isLoadingTools && !has(t)：整批进行中且该工具尚未返回——覆盖首帧/刷新时
  //     未完成卡片的 loading 外观。某工具结果一落进 toolVersions，has(t) 即为 true，
  //     该卡片立刻脱离 loading（哪怕全局 isLoadingTools 还为 true），其它卡片不受影响。
  const isToolVersionLoading = isLoading;
  const isOutdated = isUpdateAvailable(tool?.version, tool?.latest_version);
  // 已安装却跑不起来（如 Node 版本不达标）：用它区分卡片文案与按钮，避免把
  // "装了跑不起来"误判成"未安装"而给出无用的安装按钮（重装同一版本解决不了）。
  const installedButBroken = Boolean(tool?.installed_but_broken);
  // loading 和 broken 都没有可执行动作；其余按是否已装/是否过期选择。
  const action: ToolLifecycleAction | null =
    isToolVersionLoading || installedButBroken
      ? null
      : !tool?.version
        ? "install"
        : isOutdated
          ? "update"
          : null;

  const title = tool?.version || tool?.error || t("common.unknown");

  return (
    <motion.div
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.3, delay: 0.15 + index * 0.04 }}
      className="flex min-h-[150px] flex-col gap-3 rounded-xl border border-border bg-gradient-to-br from-card/80 to-card/40 p-4 shadow-sm transition-colors hover:border-primary/30"
    >
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 items-center gap-2">
          <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md bg-background/80 text-muted-foreground">
            {appConfig?.icon ?? <Terminal className="h-4 w-4" />}
          </span>
          <div className="min-w-0">
            <div className="truncate text-sm font-medium">{displayName}</div>
            {tool?.env_type && ENV_BADGE_CONFIG[tool.env_type] && (
              <span
                className={`mt-1 inline-flex w-fit text-[9px] px-1.5 py-0.5 rounded-full border ${ENV_BADGE_CONFIG[tool.env_type].className}`}
              >
                {t(ENV_BADGE_CONFIG[tool.env_type].labelKey)}
                {tool.wsl_distro ? ` · ${tool.wsl_distro}` : ""}
              </span>
            )}
          </div>
        </div>
        {isToolVersionLoading ? (
          <Loader2 className="mt-1 h-4 w-4 animate-spin text-muted-foreground" />
        ) : tool?.version ? (
          isOutdated ? (
            <span className="mt-1 shrink-0 rounded-full border border-yellow-500/20 bg-yellow-500/10 px-1.5 py-0.5 text-[10px] text-yellow-600 dark:text-yellow-400">
              {t("settings.updateAvailableShort")}
            </span>
          ) : (
            <CheckCircle2 className="mt-1 h-4 w-4 shrink-0 text-green-500" />
          )
        ) : (
          <AlertCircle className="mt-1 h-4 w-4 shrink-0 text-yellow-500" />
        )}
      </div>

      <div className="space-y-1.5 text-xs">
        <div className="flex items-center justify-between gap-3">
          <span className="text-muted-foreground">
            {t("settings.currentVersion")}
          </span>
          <span
            className="min-w-0 truncate font-mono text-foreground"
            title={title}
          >
            {isToolVersionLoading
              ? t("common.loading")
              : tool?.version
                ? tool.version
                : installedButBroken
                  ? t("settings.installedNotRunnable")
                  : t("common.notInstalled")}
          </span>
        </div>
        <div className="flex items-center justify-between gap-3">
          <span className="text-muted-foreground">
            {t("settings.latestVersion")}
          </span>
          <span className="min-w-0 truncate font-mono text-foreground">
            {isToolVersionLoading
              ? t("common.loading")
              : tool?.latest_version || t("common.unknown")}
          </span>
        </div>
        {!isToolVersionLoading && !tool?.version && tool?.error && (
          <div className="truncate text-[11px] text-muted-foreground">
            {tool.error}
          </div>
        )}
      </div>

      {tool?.env_type === "wsl" && (
        <div className="flex flex-wrap gap-2">
          <Select
            value={wslShell?.wslShell || "auto"}
            onValueChange={(v) => onShellChange(toolName, v)}
            disabled={isToolVersionLoading || isAnyBusy}
          >
            <SelectTrigger
              aria-label={t("settings.wslShell", { tool: toolName })}
              className="h-7 w-[82px] text-xs"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="auto">{t("common.auto")}</SelectItem>
              {WSL_SHELL_OPTIONS.map((shell) => (
                <SelectItem key={shell} value={shell}>
                  {shell}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <Select
            value={wslShell?.wslShellFlag || "auto"}
            onValueChange={(v) => onShellFlagChange(toolName, v)}
            disabled={isToolVersionLoading || isAnyBusy}
          >
            <SelectTrigger
              aria-label={t("settings.wslShellFlag", { tool: toolName })}
              className="h-7 w-[82px] text-xs"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="auto">{t("common.auto")}</SelectItem>
              {WSL_SHELL_FLAG_OPTIONS.map((flag) => (
                <SelectItem key={flag} value={flag}>
                  {flag}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
      )}

      {/* 多处安装冲突诊断结果：仅在懒触发后有数据时渲染。 */}
      {conflicts && conflicts.length > 0 && (
        <div className="space-y-1.5 rounded-lg border border-yellow-500/20 bg-yellow-500/5 p-2.5">
          <div className="text-[11px] font-medium text-yellow-600 dark:text-yellow-400">
            {t("settings.toolConflictTitle")}
          </div>
          <p className="text-[10px] leading-snug text-muted-foreground">
            {t("settings.toolConflictHint")}
          </p>
          <ul className="space-y-1.5">
            {conflicts.map((inst) => (
              <li key={inst.path}>
                <ToolInstallRow inst={inst} />
              </li>
            ))}
          </ul>
        </div>
      )}

      <div className="mt-auto flex items-center justify-end">
        {isToolVersionLoading ? (
          <span className="text-xs text-muted-foreground">
            {t("common.loading")}
          </span>
        ) : installedButBroken ? (
          // 已安装但跑不起来：重装无济于事，不给按钮，给一句指向环境的提示。
          <span className="text-xs text-yellow-600 dark:text-yellow-400">
            {t("settings.toolCheckEnv")}
          </span>
        ) : action ? (
          <Button
            size="sm"
            variant={action === "install" ? "outline" : "default"}
            className="h-7 gap-1.5 text-xs"
            onClick={() => onRunAction(toolName, action)}
            disabled={isToolVersionLoading || isAnyBusy}
          >
            {runningAction ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : action === "install" ? (
              <Download className="h-3.5 w-3.5" />
            ) : (
              <ArrowUpCircle className="h-3.5 w-3.5" />
            )}
            {/* loading 时文案保持不变、仅图标切换为 spinner，
                          按钮宽度恒定，避免"升级"→"升级中…"导致的抖动。 */}
            {action === "install"
              ? t("settings.toolInstall")
              : t("settings.toolUpdate")}
          </Button>
        ) : (
          <span className="text-xs text-muted-foreground">
            {t("settings.toolReady")}
          </span>
        )}
      </div>
    </motion.div>
  );
}
