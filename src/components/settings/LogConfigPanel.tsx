import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Switch } from "@/components/ui/switch";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { QueryErrorState } from "@/components/common/QueryErrorState";
import { settingsApi, type LogConfig } from "@/lib/api/settings";
import { settingsKeys } from "@/lib/query/keys";
import { useLogConfigQuery } from "@/lib/query/queries";

const LOG_LEVELS = ["error", "warn", "info", "debug", "trace"] as const;

// Shown, disabled, until the saved config loads. Never written.
const PLACEHOLDER_LOG_CONFIG: LogConfig = { enabled: true, level: "info" };

export function LogConfigPanel() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const logConfigQuery = useLogConfigQuery();
  // Controls stay disabled until the config has loaded, so a failed load can
  // never write the placeholder over the saved settings (CCS-288).
  const loaded = logConfigQuery.data !== undefined;
  const config = logConfigQuery.data ?? PLACEHOLDER_LOG_CONFIG;

  const handleChange = async (updates: Partial<LogConfig>) => {
    await queryClient.cancelQueries({ queryKey: settingsKeys.logConfig });
    const previous = queryClient.getQueryData<LogConfig>(
      settingsKeys.logConfig,
    );
    if (!previous) return;
    const newConfig = { ...previous, ...updates };
    queryClient.setQueryData(settingsKeys.logConfig, newConfig);
    try {
      await settingsApi.setLogConfig(newConfig);
    } catch (e) {
      console.error("Failed to save log config:", e);
      toast.error(String(e));
      queryClient.setQueryData(settingsKeys.logConfig, previous);
      // A change made meanwhile may have been saved: reload what is saved.
      void queryClient.invalidateQueries({ queryKey: settingsKeys.logConfig });
    }
  };

  // Nothing until the first load has finished; a retry keeps the panel.
  if (!logConfigQuery.isFetched) return null;

  return (
    <div className="space-y-6">
      {logConfigQuery.isError && !loaded && (
        <QueryErrorState
          title={t("settings.advanced.logConfig.loadFailed")}
          error={logConfigQuery.error}
          retrying={logConfigQuery.isFetching}
          onRetry={() => void logConfigQuery.refetch()}
        />
      )}
      <div className="flex items-center justify-between">
        <div className="space-y-0.5">
          <Label>{t("settings.advanced.logConfig.enabled")}</Label>
          <p className="text-xs text-muted-foreground">
            {t("settings.advanced.logConfig.enabledDescription")}
          </p>
        </div>
        <Switch
          checked={config.enabled}
          disabled={!loaded}
          onCheckedChange={(checked) => handleChange({ enabled: checked })}
        />
      </div>

      <div className="flex items-center justify-between">
        <div className="space-y-0.5">
          <Label>{t("settings.advanced.logConfig.level")}</Label>
          <p className="text-xs text-muted-foreground">
            {t("settings.advanced.logConfig.levelDescription")}
          </p>
        </div>
        <Select
          value={config.level}
          disabled={!loaded || !config.enabled}
          onValueChange={(value) =>
            handleChange({ level: value as LogConfig["level"] })
          }
        >
          <SelectTrigger className="w-[120px]">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {LOG_LEVELS.map((level) => (
              <SelectItem key={level} value={level}>
                {t(`settings.advanced.logConfig.levels.${level}`)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>

      {/* 日志级别说明 */}
      <div className="rounded-lg bg-muted/50 p-4 text-xs space-y-1.5">
        <p className="font-medium text-muted-foreground mb-2">
          {t("settings.advanced.logConfig.levelHint")}
        </p>
        <div className="grid gap-1 text-muted-foreground">
          <p>
            <span className="font-mono text-red-500">error</span> -{" "}
            {t("settings.advanced.logConfig.levelDesc.error")}
          </p>
          <p>
            <span className="font-mono text-orange-500">warn</span> -{" "}
            {t("settings.advanced.logConfig.levelDesc.warn")}
          </p>
          <p>
            <span className="font-mono text-blue-500">info</span> -{" "}
            {t("settings.advanced.logConfig.levelDesc.info")}
          </p>
          <p>
            <span className="font-mono text-green-500">debug</span> -{" "}
            {t("settings.advanced.logConfig.levelDesc.debug")}
          </p>
          <p>
            <span className="font-mono text-gray-500">trace</span> -{" "}
            {t("settings.advanced.logConfig.levelDesc.trace")}
          </p>
        </div>
      </div>
    </div>
  );
}
