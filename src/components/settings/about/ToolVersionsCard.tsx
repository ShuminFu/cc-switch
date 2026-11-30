import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowUpCircle, Loader2, RefreshCw, Stethoscope } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ToolUpgradeConfirmDialog } from "../ToolUpgradeConfirmDialog";
import { ToolCard } from "./ToolCard";
import {
  TOOL_NAMES,
  toolDisplayName,
  type ToolName,
  type WslShellPreference,
} from "./toolMeta";
import { useToolLifecycle } from "./useToolLifecycle";
import { useToolVersions } from "./useToolVersions";

/** Local environment check: one card per CLI tool plus bulk actions. */
export function ToolVersionsCard() {
  const { t } = useTranslation();
  const [wslShellByTool, setWslShellByTool] = useState<
    Record<string, WslShellPreference>
  >({});
  const {
    toolVersionByName,
    isToolFetching,
    isLoadingTools,
    updatableToolNames,
    refreshTool,
    refreshAll,
  } = useToolVersions(wslShellByTool);
  const lifecycle = useToolLifecycle({
    toolVersionByName,
    wslShellByTool,
    refreshTool,
  });
  const { isAnyBusy, batchAction, isDiagnosingAll } = lifecycle;

  const changeShellPreference = async (
    toolName: ToolName,
    patch: WslShellPreference,
  ) => {
    const nextPref: WslShellPreference = {
      ...(wslShellByTool[toolName] ?? {}),
      ...patch,
    };
    setWslShellByTool((prev) => ({ ...prev, [toolName]: nextPref }));
    await refreshTool(toolName, { [toolName]: nextPref });
  };

  return (
    <div className="space-y-3">
      <div className="flex flex-col gap-2 px-1 sm:flex-row sm:items-center sm:justify-between">
        <h3 className="text-sm font-medium">{t("settings.localEnvCheck")}</h3>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            size="sm"
            variant="outline"
            className="h-7 gap-1.5 text-xs"
            onClick={() => lifecycle.handleDiagnoseAll()}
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
            onClick={() => void refreshAll()}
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
            onClick={() =>
              lifecycle.handleRunToolAction(updatableToolNames, "update")
            }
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
        {TOOL_NAMES.map((toolName, index) => (
          <ToolCard
            key={toolName}
            toolName={toolName}
            index={index}
            tool={toolVersionByName.get(toolName)}
            isLoading={isToolFetching(toolName)}
            isAnyBusy={isAnyBusy}
            runningAction={lifecycle.toolActions[toolName]}
            conflicts={lifecycle.toolDiagnostics[toolName]}
            wslShell={wslShellByTool[toolName]}
            onShellChange={(name, value) =>
              void changeShellPreference(name, {
                wslShell: value === "auto" ? null : value,
              })
            }
            onShellFlagChange={(name, value) =>
              void changeShellPreference(name, {
                wslShellFlag: value === "auto" ? null : value,
              })
            }
            onRunAction={(name, action) =>
              void lifecycle.handleRunToolAction([name], action)
            }
          />
        ))}
      </div>

      <ToolUpgradeConfirmDialog
        isOpen={lifecycle.pendingUpgrade !== null}
        plans={lifecycle.pendingUpgrade?.plans ?? []}
        displayName={toolDisplayName}
        onConfirm={lifecycle.handleConfirmUpgrade}
        onCancel={lifecycle.handleCancelUpgrade}
      />
    </div>
  );
}
