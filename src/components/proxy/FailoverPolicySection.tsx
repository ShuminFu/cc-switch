import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { failoverApi } from "@/lib/api/failover";
import {
  useAvailableProvidersForFailover,
  useFailoverQueue,
} from "@/lib/query/failover";
import type { FailoverPolicy } from "@/types/generated/FailoverPolicy";
import type { FailbackMode } from "@/types/generated/FailbackMode";
import type { BalancingStrategy } from "@/types/generated/BalancingStrategy";
import { extractErrorMessage } from "@/utils/errorUtils";

const NO_EMERGENCY = "__none__";

/** Set or clear one provider's entry in a per-provider number map. */
function withEntry(
  map: Record<string, number>,
  providerId: string,
  value: number,
  keepWhen: (v: number) => boolean,
): Record<string, number> {
  const next = { ...map };
  if (keepWhen(value)) next[providerId] = value;
  else delete next[providerId];
  return next;
}

/**
 * Per-app failover policy: same-provider retries and fail-back (FEAT-13),
 * load balancing (PX-06), sticky sessions (PX-07), per-provider concurrency
 * limits (PX-08) and the emergency provider (PX-14).
 */
export function FailoverPolicySection({
  appType,
  disabled,
}: {
  appType: string;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const queryKey = ["failoverPolicy", appType];
  const { data } = useQuery({
    queryKey,
    queryFn: () => failoverApi.getFailoverPolicy(appType),
  });
  const { data: queue = [] } = useFailoverQueue(appType);
  const { data: others = [] } = useAvailableProvidersForFailover(appType);
  const [draft, setDraft] = useState<FailoverPolicy | null>(null);
  useEffect(() => {
    if (data) setDraft(data);
  }, [data]);

  const save = useMutation({
    mutationFn: (policy: FailoverPolicy) =>
      failoverApi.setFailoverPolicy(appType, policy),
    onSuccess: (saved) => {
      queryClient.setQueryData(queryKey, saved);
      toast.success(t("failoverPolicy.saved"));
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  if (!draft) return null;
  const update = (patch: Partial<FailoverPolicy>) =>
    setDraft({ ...draft, ...patch });

  const weights = draft.weights ?? {};
  const maxConcurrency = draft.maxConcurrency ?? {};
  const emergencyCandidates = [
    ...queue.map((item) => ({ id: item.providerId, name: item.providerName })),
    ...others.map((p) => ({ id: p.id, name: p.name })),
  ];

  return (
    <div className="space-y-3 rounded-lg border p-4">
      <div>
        <h4 className="text-sm font-medium">{t("failoverPolicy.title")}</h4>
        <p className="text-xs text-muted-foreground">
          {t("failoverPolicy.description")}
        </p>
      </div>
      <div className="grid gap-4 md:grid-cols-2">
        <div className="space-y-1">
          <Label htmlFor={`retries-${appType}`}>
            {t("failoverPolicy.perProviderRetries")}
          </Label>
          <Input
            id={`retries-${appType}`}
            type="number"
            min={0}
            max={3}
            value={draft.perProviderRetries}
            disabled={disabled}
            onChange={(e) =>
              update({ perProviderRetries: Number(e.target.value) || 0 })
            }
          />
        </div>
        <div className="space-y-1">
          <Label htmlFor={`backoff-${appType}`}>
            {t("failoverPolicy.retryBackoffMs")}
          </Label>
          <Input
            id={`backoff-${appType}`}
            type="number"
            min={100}
            max={10000}
            step={100}
            value={draft.retryBackoffMs}
            disabled={disabled}
            onChange={(e) =>
              update({ retryBackoffMs: Number(e.target.value) || 500 })
            }
          />
        </div>
        <div className="space-y-1">
          <Label htmlFor={`failback-${appType}`}>
            {t("failoverPolicy.failbackMode")}
          </Label>
          <Select
            value={draft.failbackMode}
            disabled={disabled}
            onValueChange={(value) =>
              update({ failbackMode: value as FailbackMode })
            }
          >
            <SelectTrigger id={`failback-${appType}`}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="immediate">
                {t("failoverPolicy.modes.immediate")}
              </SelectItem>
              <SelectItem value="afterDwell">
                {t("failoverPolicy.modes.afterDwell")}
              </SelectItem>
              <SelectItem value="manual">
                {t("failoverPolicy.modes.manual")}
              </SelectItem>
            </SelectContent>
          </Select>
        </div>
        <div className="space-y-1">
          <Label htmlFor={`dwell-${appType}`}>
            {t("failoverPolicy.dwellSeconds")}
          </Label>
          <Input
            id={`dwell-${appType}`}
            type="number"
            min={0}
            value={draft.dwellSeconds}
            disabled={disabled || draft.failbackMode !== "afterDwell"}
            onChange={(e) =>
              update({ dwellSeconds: Number(e.target.value) || 0 })
            }
          />
        </div>
        <div className="space-y-1">
          <Label htmlFor={`balancing-${appType}`}>
            {t("failoverPolicy.balancing")}
          </Label>
          <Select
            value={draft.balancing ?? "ordered"}
            disabled={disabled}
            onValueChange={(value) =>
              update({ balancing: value as BalancingStrategy })
            }
          >
            <SelectTrigger id={`balancing-${appType}`}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="ordered">
                {t("failoverPolicy.balancingModes.ordered")}
              </SelectItem>
              <SelectItem value="weighted">
                {t("failoverPolicy.balancingModes.weighted")}
              </SelectItem>
              <SelectItem value="fastest">
                {t("failoverPolicy.balancingModes.fastest")}
              </SelectItem>
            </SelectContent>
          </Select>
          <p className="text-xs text-muted-foreground">
            {t("failoverPolicy.balancingHint")}
          </p>
        </div>
        <div className="space-y-1">
          <Label htmlFor={`emergency-${appType}`}>
            {t("failoverPolicy.emergencyProvider")}
          </Label>
          <Select
            value={draft.emergencyProviderId ?? NO_EMERGENCY}
            disabled={disabled}
            onValueChange={(value) =>
              update({
                emergencyProviderId: value === NO_EMERGENCY ? null : value,
              })
            }
          >
            <SelectTrigger id={`emergency-${appType}`}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={NO_EMERGENCY}>
                {t("failoverPolicy.emergencyNone")}
              </SelectItem>
              {emergencyCandidates.map((p) => (
                <SelectItem key={p.id} value={p.id}>
                  {p.name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <p className="text-xs text-muted-foreground">
            {t("failoverPolicy.emergencyProviderHint")}
          </p>
        </div>
        <div className="space-y-1 md:col-span-2">
          <div className="flex items-center justify-between gap-4">
            <div>
              <Label htmlFor={`sticky-${appType}`}>
                {t("failoverPolicy.stickySessions")}
              </Label>
              <p className="text-xs text-muted-foreground">
                {t("failoverPolicy.stickySessionsHint")}
              </p>
            </div>
            <Switch
              id={`sticky-${appType}`}
              checked={draft.stickySessions ?? false}
              disabled={disabled}
              onCheckedChange={(checked) => update({ stickySessions: checked })}
            />
          </div>
        </div>
        <div className="space-y-1">
          <Label htmlFor={`sticky-ttl-${appType}`}>
            {t("failoverPolicy.stickyTtlSeconds")}
          </Label>
          <Input
            id={`sticky-ttl-${appType}`}
            type="number"
            min={60}
            value={draft.stickyTtlSeconds ?? 3600}
            disabled={disabled || !draft.stickySessions}
            onChange={(e) =>
              update({ stickyTtlSeconds: Number(e.target.value) || 3600 })
            }
          />
        </div>
        <div className="space-y-1">
          <Label htmlFor={`queue-timeout-${appType}`}>
            {t("failoverPolicy.queueTimeoutMs")}
          </Label>
          <Input
            id={`queue-timeout-${appType}`}
            type="number"
            min={0}
            step={1000}
            value={draft.queueTimeoutMs ?? 30000}
            disabled={disabled}
            onChange={(e) =>
              update({ queueTimeoutMs: Number(e.target.value) || 0 })
            }
          />
        </div>
      </div>

      {queue.length > 0 && (
        <div className="space-y-2">
          <h5 className="text-xs font-medium">
            {t("failoverPolicy.providerSettings")}
          </h5>
          <div className="grid grid-cols-[1fr_6rem_8rem] items-center gap-2 text-xs text-muted-foreground">
            <span />
            <span>{t("failoverPolicy.weight")}</span>
            <span>{t("failoverPolicy.maxConcurrency")}</span>
          </div>
          {queue.map((item) => (
            <div
              key={item.providerId}
              className="grid grid-cols-[1fr_6rem_8rem] items-center gap-2"
            >
              <span className="truncate text-sm">{item.providerName}</span>
              <Input
                type="number"
                min={0}
                aria-label={`${t("failoverPolicy.weight")} ${item.providerName}`}
                value={weights[item.providerId] ?? 1}
                disabled={disabled || draft.balancing !== "weighted"}
                onChange={(e) =>
                  update({
                    weights: withEntry(
                      weights,
                      item.providerId,
                      Math.max(0, Number(e.target.value) || 0),
                      (v) => v !== 1,
                    ),
                  })
                }
              />
              <Input
                type="number"
                min={0}
                aria-label={`${t("failoverPolicy.maxConcurrency")} ${item.providerName}`}
                value={maxConcurrency[item.providerId] ?? 0}
                disabled={disabled}
                onChange={(e) =>
                  update({
                    maxConcurrency: withEntry(
                      maxConcurrency,
                      item.providerId,
                      Math.max(0, Number(e.target.value) || 0),
                      (v) => v > 0,
                    ),
                  })
                }
              />
            </div>
          ))}
        </div>
      )}

      <div className="flex justify-end">
        <Button
          size="sm"
          disabled={disabled || save.isPending}
          onClick={() => save.mutate(draft)}
        >
          {t("common.save")}
        </Button>
      </div>
    </div>
  );
}
