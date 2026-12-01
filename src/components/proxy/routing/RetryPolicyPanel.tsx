import type { AppId } from "@/lib/api/types";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import type { RetryKind, RetryOn, RetryPolicy } from "@/types/routing";
import { appPolicy, useRoutingPolicy } from "./usePolicy";

export const DEFAULT_RETRY_POLICY: RetryPolicy = {
  sameProviderRetries: 0,
  backoffBaseMs: 250,
  backoffMaxMs: 4000,
  jitter: true,
  retryOn: ["connect_error", 502, 503, 529],
  neverRetry: [],
};

/** Parses "502, 503 529" into HTTP statuses (invalid entries dropped). */
export function parseStatuses(text: string): number[] {
  return text
    .split(/[\s,]+/)
    .map((s) => Number(s))
    .filter((n) => Number.isInteger(n) && n >= 100 && n <= 599);
}

const KINDS: RetryKind[] = ["connect_error", "timeout"];

/**
 * Retry policy of an app (CCS-706): same-provider retries with exponential
 * backoff before failover, which failures qualify, and statuses that end
 * the request without failover. Bounded by the proxy timeouts.
 */
export function RetryPolicyPanel({ appType }: { appType: AppId }) {
  const { t } = useTranslation();
  const { policy, saveApp, isSaving } = useRoutingPolicy();
  const [draft, setDraft] = useState<RetryPolicy>(DEFAULT_RETRY_POLICY);
  const [statuses, setStatuses] = useState("");
  const [never, setNever] = useState("");

  useEffect(() => {
    const retry = appPolicy(policy, appType).retry ?? DEFAULT_RETRY_POLICY;
    setDraft(retry);
    setStatuses(
      retry.retryOn
        .filter((r): r is number => typeof r === "number")
        .join(", "),
    );
    setNever(retry.neverRetry.join(", "));
  }, [policy, appType]);

  const kinds = draft.retryOn.filter(
    (r): r is RetryKind => typeof r === "string",
  );
  const toggleKind = (kind: RetryKind) =>
    setDraft((d) => ({
      ...d,
      retryOn: kinds.includes(kind)
        ? d.retryOn.filter((r) => r !== kind)
        : [...d.retryOn, kind],
    }));

  const onSave = () => {
    const retryOn: RetryOn[] = [...kinds, ...parseStatuses(statuses)];
    void saveApp(appType, (current) => ({
      ...current,
      retry: {
        ...draft,
        sameProviderRetries: Math.min(
          5,
          Math.max(0, Math.round(draft.sameProviderRetries)),
        ),
        retryOn,
        neverRetry: parseStatuses(never),
      },
    }));
  };

  const num = (value: string) => {
    const n = Number(value);
    return Number.isFinite(n) && n >= 0 ? Math.round(n) : 0;
  };

  return (
    <div className="space-y-3 text-xs">
      <div className="grid grid-cols-3 gap-2">
        <label className="space-y-1">
          <span>{t("routing.retry.sameProvider")}</span>
          <Input
            className="h-7 text-xs"
            inputMode="numeric"
            value={draft.sameProviderRetries}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                sameProviderRetries: num(e.target.value),
              }))
            }
          />
        </label>
        <label className="space-y-1">
          <span>{t("routing.retry.backoffBase")}</span>
          <Input
            className="h-7 text-xs"
            inputMode="numeric"
            value={draft.backoffBaseMs}
            onChange={(e) =>
              setDraft((d) => ({ ...d, backoffBaseMs: num(e.target.value) }))
            }
          />
        </label>
        <label className="space-y-1">
          <span>{t("routing.retry.backoffMax")}</span>
          <Input
            className="h-7 text-xs"
            inputMode="numeric"
            value={draft.backoffMaxMs}
            onChange={(e) =>
              setDraft((d) => ({ ...d, backoffMaxMs: num(e.target.value) }))
            }
          />
        </label>
      </div>
      <label className="flex items-center gap-2">
        <Switch
          checked={draft.jitter}
          onCheckedChange={(jitter) => setDraft((d) => ({ ...d, jitter }))}
        />
        <span>{t("routing.retry.jitter")}</span>
      </label>
      <div className="flex flex-wrap items-center gap-3">
        <span>{t("routing.retry.retryOn")}</span>
        {KINDS.map((kind) => (
          <label key={kind} className="flex items-center gap-1">
            <input
              type="checkbox"
              checked={kinds.includes(kind)}
              onChange={() => toggleKind(kind)}
            />
            {t(`routing.retry.kind.${kind}`)}
          </label>
        ))}
        <Input
          className="h-7 w-40 text-xs"
          aria-label={t("routing.retry.statuses")}
          placeholder={t("routing.retry.statuses")}
          value={statuses}
          onChange={(e) => setStatuses(e.target.value)}
        />
      </div>
      <label className="flex items-center gap-2">
        <span>{t("routing.retry.neverRetry")}</span>
        <Input
          className="h-7 w-40 text-xs"
          aria-label={t("routing.retry.neverRetry")}
          placeholder={t("routing.retry.statuses")}
          value={never}
          onChange={(e) => setNever(e.target.value)}
        />
      </label>
      <p className="text-muted-foreground">{t("routing.retry.hint")}</p>
      <Button size="sm" onClick={onSave} disabled={isSaving}>
        {t("routing.save")}
      </Button>
    </div>
  );
}
