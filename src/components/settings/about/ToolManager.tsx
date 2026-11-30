import { Loader2, RefreshCw, ArrowUpCircle, Stethoscope } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { ToolUpgradeConfirmDialog } from "../ToolUpgradeConfirmDialog";
import { TOOL_NAMES, toolDisplayName } from "./toolConfig";
import { useToolVersions } from "./useToolVersions";
import { useToolLifecycle } from "./useToolLifecycle";
import { ToolCard } from "./ToolCard";

/** Local environment check: tool versions, diagnose, install and update. */
export function ToolManager() {
  const { t } = useTranslation();
  const {
    toolVersionByName,
    updatableToolNames,
    isLoadingTools,
    loadingTools,
    wslShellByTool,
    refreshToolVersions,
    loadAllToolVersions,
    handleToolShellChange,
    handleToolShellFlagChange,
  } = useToolVersions();
  const {
    toolActions,
    batchAction,
    toolDiagnostics,
    isDiagnosingAll,
    pendingUpgrade,
    isAnyBusy,
    handleDiagnoseAll,
    handleRunToolAction,
    handleConfirmUpgrade,
    handleCancelUpgrade,
  } = useToolLifecycle({
    toolVersionByName,
    wslShellByTool,
    refreshToolVersions,
  });

  return (
    <>
      <div className="space-y-3">
        <div className="flex flex-col gap-2 px-1 sm:flex-row sm:items-center sm:justify-between">
          <h3 className="text-sm font-medium">{t("settings.localEnvCheck")}</h3>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              size="sm"
              variant="outline"
              className="h-7 gap-1.5 text-xs"
              onClick={() => handleDiagnoseAll()}
              disabled={isLoadingTools || isAnyBusy || isDiagnosingAll}
            >
              {isDiagnosingAll ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Stethoscope className="h-3.5 w-3.5" />
              )}
              {isDiagnosingAll
                ? t("settings.toolDiagnosing")
                : t("settings.toolDiagnose")}
            </Button>
            <Button
              size="sm"
              variant="outline"
              className="h-7 gap-1.5 text-xs"
              onClick={() => loadAllToolVersions({ force: true })}
              disabled={isLoadingTools || isAnyBusy}
            >
              <RefreshCw
                className={
                  isLoadingTools ? "h-3.5 w-3.5 animate-spin" : "h-3.5 w-3.5"
                }
              />
              {isLoadingTools ? t("common.refreshing") : t("common.refresh")}
            </Button>
            <Button
              size="sm"
              className="h-7 gap-1.5 text-xs"
              onClick={() => handleRunToolAction(updatableToolNames, "update")}
              disabled={
                isLoadingTools || isAnyBusy || updatableToolNames.length === 0
              }
            >
              {batchAction === "update" ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <ArrowUpCircle className="h-3.5 w-3.5" />
              )}
              {t("settings.updateAllTools", {
                count: updatableToolNames.length,
              })}
            </Button>
          </div>
        </div>

        <div className="grid gap-3 px-1 sm:grid-cols-2 xl:grid-cols-3">
          {TOOL_NAMES.map((toolName, index) => {
            // 单卡片 loading 用「结果是否已到」而非「整批是否结束」驱动，实现渐进式刷新：
            //   - loadingTools[t]：本工具探测在途（首次加载或单工具刷新）；
            //   - isLoadingTools && !has(t)：整批进行中且该工具尚未返回——覆盖首帧/刷新时
            //     未完成卡片的 loading 外观。某工具结果一落进 toolVersions，has(t) 即为 true，
            //     该卡片立刻脱离 loading（哪怕全局 isLoadingTools 还为 true），其它卡片不受影响。
            const isToolVersionLoading =
              Boolean(loadingTools[toolName]) ||
              (isLoadingTools && !toolVersionByName.has(toolName));

            return (
              <ToolCard
                key={toolName}
                toolName={toolName}
                index={index}
                tool={toolVersionByName.get(toolName)}
                isToolVersionLoading={isToolVersionLoading}
                runningAction={toolActions[toolName]}
                conflicts={toolDiagnostics[toolName]}
                wslShell={wslShellByTool[toolName]}
                isAnyBusy={isAnyBusy}
                onShellChange={handleToolShellChange}
                onShellFlagChange={handleToolShellFlagChange}
                onRunAction={handleRunToolAction}
              />
            );
          })}
        </div>
      </div>

      <ToolUpgradeConfirmDialog
        isOpen={pendingUpgrade !== null}
        plans={pendingUpgrade?.plans ?? []}
        displayName={toolDisplayName}
        onConfirm={handleConfirmUpgrade}
        onCancel={handleCancelUpgrade}
      />
    </>
  );
}
