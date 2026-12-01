/**
 * 主动健康探测（PRX-F2）
 *
 * 默认关闭。开启后，代理只对熔断器处于 Open / HalfOpen 的供应商发送
 * 模型列表请求（GET …/models），不发送任何提示词、不消耗 token；
 * 每个供应商在设定的间隔（60 秒 – 1 小时）内最多探测一次。
 */
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Loader2 } from "lucide-react";
import { Switch } from "@/components/ui/switch";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { cn } from "@/lib/utils";
import { notifyError } from "@/lib/errors/notify";
import {
  proxyFeaturesApi,
  type HealthProbeConfig,
  type ProbeRecord,
} from "@/lib/api/proxyFeatures";
import { queryKeys } from "@/lib/query/keys";

const CONFIG_KEY = queryKeys.healthProbeConfig;
const HISTORY_KEY = queryKeys.healthProbeHistory;
const INTERVALS = [60, 120, 300, 600, 1800, 3600];

const OUTCOME_STYLE: Record<ProbeRecord["outcome"], string> = {
  healthy: "text-emerald-600 dark:text-emerald-400",
  unhealthy: "text-red-600 dark:text-red-400",
  inconclusive: "text-amber-600 dark:text-amber-400",
  skipped: "text-muted-foreground",
};

export function HealthProbePanel({ isRunning }: { isRunning: boolean }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();

  const { data: config } = useQuery({
    queryKey: CONFIG_KEY,
    queryFn: () => proxyFeaturesApi.getHealthProbeConfig(),
  });
  const { data: history = [], isLoading } = useQuery({
    queryKey: HISTORY_KEY,
    queryFn: () => proxyFeaturesApi.getHealthProbeHistory(null),
    enabled: isRunning,
    refetchInterval: isRunning && config?.enabled ? 10000 : false,
  });

  const save = useMutation({
    mutationFn: (next: HealthProbeConfig) =>
      proxyFeaturesApi.setHealthProbeConfig(next),
    onSuccess: (saved) => queryClient.setQueryData(CONFIG_KEY, saved),
    onError: (error) => notifyError(t("proxyFeatures.probe.saveFailed"), error),
  });

  const current: HealthProbeConfig = config ?? {
    enabled: false,
    intervalSecs: 120,
  };

  return (
    <div className="space-y-4" data-testid="health-probe-panel">
      <div className="flex items-start justify-between gap-4">
        <div>
          <Label htmlFor="health-probe-enabled" className="text-sm font-medium">
            {t("proxyFeatures.probe.enable")}
          </Label>
          <p className="text-xs text-muted-foreground">
            {t("proxyFeatures.probe.enableHint")}
          </p>
        </div>
        <Switch
          id="health-probe-enabled"
          checked={current.enabled}
          disabled={save.isPending}
          onCheckedChange={(enabled) => save.mutate({ ...current, enabled })}
        />
      </div>

      <div className="flex items-center justify-between gap-4">
        <Label className="text-sm">{t("proxyFeatures.probe.interval")}</Label>
        <Select
          value={String(current.intervalSecs)}
          disabled={!current.enabled || save.isPending}
          onValueChange={(v) =>
            save.mutate({ ...current, intervalSecs: Number(v) })
          }
        >
          <SelectTrigger className="w-40">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {INTERVALS.map((secs) => (
              <SelectItem key={secs} value={String(secs)}>
                {secs < 60 * 60
                  ? t("proxyFeatures.probe.minutes", { n: secs / 60 })
                  : t("proxyFeatures.probe.hour")}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>

      <div className="space-y-2">
        <h4 className="text-sm font-semibold">
          {t("proxyFeatures.probe.history")}
        </h4>
        {!isRunning ? (
          <p className="text-xs text-muted-foreground">
            {t("proxyFeatures.probe.notRunning")}
          </p>
        ) : isLoading ? (
          <Loader2 className="h-4 w-4 animate-spin text-muted-foreground" />
        ) : history.length === 0 ? (
          <p className="text-xs text-muted-foreground">
            {t("proxyFeatures.probe.empty")}
          </p>
        ) : (
          <ul className="max-h-56 space-y-1 overflow-y-auto text-xs">
            {history.map((r) => (
              <li
                key={`${r.at}-${r.providerId}`}
                className="flex flex-wrap items-center gap-x-3 gap-y-0.5 rounded border border-border/40 px-2 py-1"
              >
                <span className="tabular-nums text-muted-foreground">
                  {new Date(r.at).toLocaleTimeString()}
                </span>
                <span className="font-medium">
                  {r.appType} · {r.providerName}
                </span>
                <span className={cn(OUTCOME_STYLE[r.outcome])}>
                  {t(`proxyFeatures.probe.outcomes.${r.outcome}`)}
                  {r.httpStatus != null && ` (${r.httpStatus})`}
                </span>
                <span className="text-muted-foreground">
                  {t(`proxyFeatures.breaker.states.${r.breakerBefore}`)} →{" "}
                  {t(`proxyFeatures.breaker.states.${r.breakerAfter}`)}
                </span>
                {r.latencyMs > 0 && (
                  <span className="tabular-nums text-muted-foreground">
                    {r.latencyMs} ms
                  </span>
                )}
                {r.message && (
                  <span className="text-muted-foreground">{r.message}</span>
                )}
                {r.manual && (
                  <span className="text-muted-foreground">
                    {t("proxyFeatures.probe.manual")}
                  </span>
                )}
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
