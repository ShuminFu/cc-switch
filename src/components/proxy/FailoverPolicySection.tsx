import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Button } from "@/components/ui/button";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { failoverApi } from "@/lib/api/failover";
import type { FailoverPolicy } from "@/types/generated/FailoverPolicy";
import type { FailbackMode } from "@/types/generated/FailbackMode";
import { extractErrorMessage } from "@/utils/errorUtils";

/** Same-provider retries and fail-back behaviour for one app (FEAT-13). */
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
      </div>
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
