import type { AppId } from "@/lib/api/types";
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { routingApi } from "@/lib/api/routing";
import { queryKeys } from "@/lib/query/keys";
import type { LimitAction, ProviderLimits } from "@/types/routing";
import { appPolicy, useRoutingPolicy } from "./usePolicy";

/** Editable form of one provider's limits (inputs keep raw text). */
interface LimitDraft {
  maxConcurrency: string;
  rpm: string;
  tpm: string;
  whenExhausted: LimitAction;
  maxWaitMs: string;
}

const DEFAULT_WAIT_MS = 10_000;
const MAX_WAIT_MS = 120_000;

const EMPTY_DRAFT: LimitDraft = {
  maxConcurrency: "",
  rpm: "",
  tpm: "",
  whenExhausted: "queue",
  maxWaitMs: String(DEFAULT_WAIT_MS),
};

/** A positive integer, or null for blank / invalid input ("no limit"). */
export function parseLimit(value: string): number | null {
  const n = Number(value.trim());
  return value.trim() === "" || !Number.isFinite(n) || n < 1
    ? null
    : Math.round(n);
}

/** The stored limits of a draft, or null when it sets no limit. */
export function draftToLimits(draft: LimitDraft): ProviderLimits | null {
  const maxConcurrency = parseLimit(draft.maxConcurrency);
  const rpm = parseLimit(draft.rpm);
  const tpm = parseLimit(draft.tpm);
  if (maxConcurrency === null && rpm === null && tpm === null) return null;
  const wait = Number(draft.maxWaitMs);
  return {
    maxConcurrency,
    rpm,
    tpm,
    whenExhausted: draft.whenExhausted,
    maxWaitMs: Number.isFinite(wait)
      ? Math.min(MAX_WAIT_MS, Math.max(0, Math.round(wait)))
      : DEFAULT_WAIT_MS,
  };
}

function toDraft(limits: ProviderLimits | undefined): LimitDraft {
  if (!limits) return EMPTY_DRAFT;
  return {
    maxConcurrency: limits.maxConcurrency ? String(limits.maxConcurrency) : "",
    rpm: limits.rpm ? String(limits.rpm) : "",
    tpm: limits.tpm ? String(limits.tpm) : "",
    whenExhausted: limits.whenExhausted ?? "queue",
    maxWaitMs: String(limits.maxWaitMs ?? DEFAULT_WAIT_MS),
  };
}

/**
 * Per-provider concurrency and RPM / TPM limits of an app (CCS-705). When a
 * provider is at a limit, requests wait in its queue (bounded) or fail over
 * at once; live usage is shown while the proxy runs.
 */
export function LimitsPanel({
  appType,
  providers,
  proxyRunning,
}: {
  appType: AppId;
  providers: { id: string; name: string }[];
  proxyRunning: boolean;
}) {
  const { t } = useTranslation();
  const { policy, saveApp, isSaving } = useRoutingPolicy();
  const [drafts, setDrafts] = useState<Record<string, LimitDraft>>({});
  const { data: usage = [] } = useQuery({
    queryKey: queryKeys.routing.limits(appType),
    queryFn: () => routingApi.getLimitUsage(appType),
    enabled: proxyRunning,
    refetchInterval: 5_000,
    refetchIntervalInBackground: false,
  });

  useEffect(() => {
    const stored = appPolicy(policy, appType).providerLimits ?? {};
    setDrafts(
      Object.fromEntries(
        Object.entries(stored).map(([id, limits]) => [id, toDraft(limits)]),
      ),
    );
  }, [policy, appType]);

  const update = (id: string, patch: Partial<LimitDraft>) =>
    setDrafts((d) => ({ ...d, [id]: { ...(d[id] ?? EMPTY_DRAFT), ...patch } }));

  const onSave = () =>
    void saveApp(appType, (current) => {
      const providerLimits: Record<string, ProviderLimits> = {};
      for (const [id, draft] of Object.entries(drafts)) {
        const limits = draftToLimits(draft);
        if (limits) providerLimits[id] = limits;
      }
      return { ...current, providerLimits };
    });

  if (providers.length === 0) {
    return (
      <p className="text-xs text-muted-foreground">
        {t("routing.limits.noProviders")}
      </p>
    );
  }

  return (
    <div className="space-y-3 text-xs">
      <div className="overflow-x-auto">
        <table className="w-full border-collapse">
          <thead className="text-left text-muted-foreground">
            <tr>
              <th className="py-1 pr-2 font-normal">
                {t("routing.limits.provider")}
              </th>
              <th className="py-1 pr-2 font-normal">
                {t("routing.limits.maxConcurrency")}
              </th>
              <th className="py-1 pr-2 font-normal">
                {t("routing.limits.rpm")}
              </th>
              <th className="py-1 pr-2 font-normal">
                {t("routing.limits.tpm")}
              </th>
              <th className="py-1 pr-2 font-normal">
                {t("routing.limits.whenExhausted")}
              </th>
              <th className="py-1 pr-2 font-normal">
                {t("routing.limits.maxWait")}
              </th>
            </tr>
          </thead>
          <tbody>
            {providers.map((p) => {
              const draft = drafts[p.id] ?? EMPTY_DRAFT;
              const live = usage.find((u) => u.providerId === p.id);
              return (
                <tr key={p.id} className="border-t align-top">
                  <td className="py-1 pr-2">
                    <div className="truncate">{p.name}</div>
                    {live && (
                      <div className="text-muted-foreground">
                        {t("routing.limits.live", {
                          inFlight: live.inFlight,
                          requests: live.requestsLastMinute,
                          tokens: live.tokensLastMinute,
                          rejected: live.rejected,
                        })}
                      </div>
                    )}
                  </td>
                  {(["maxConcurrency", "rpm", "tpm"] as const).map((field) => (
                    <td key={field} className="py-1 pr-2">
                      <Input
                        className="h-7 w-20 text-xs"
                        inputMode="numeric"
                        aria-label={`${p.name} ${t(`routing.limits.${field}`)}`}
                        placeholder={t("routing.limits.unlimited")}
                        value={draft[field]}
                        onChange={(e) =>
                          update(p.id, { [field]: e.target.value })
                        }
                      />
                    </td>
                  ))}
                  <td className="py-1 pr-2">
                    <select
                      className="h-7 rounded-md border bg-background px-1 text-xs"
                      aria-label={`${p.name} ${t("routing.limits.whenExhausted")}`}
                      value={draft.whenExhausted}
                      onChange={(e) =>
                        update(p.id, {
                          whenExhausted: e.target.value as LimitAction,
                        })
                      }
                    >
                      <option value="queue">
                        {t("routing.limits.action.queue")}
                      </option>
                      <option value="failover">
                        {t("routing.limits.action.failover")}
                      </option>
                    </select>
                  </td>
                  <td className="py-1 pr-2">
                    <Input
                      className="h-7 w-20 text-xs"
                      inputMode="numeric"
                      aria-label={`${p.name} ${t("routing.limits.maxWait")}`}
                      disabled={draft.whenExhausted === "failover"}
                      value={draft.maxWaitMs}
                      onChange={(e) =>
                        update(p.id, { maxWaitMs: e.target.value })
                      }
                    />
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      <p className="text-muted-foreground">{t("routing.limits.hint")}</p>
      <Button size="sm" onClick={onSave} disabled={isSaving}>
        {t("routing.save")}
      </Button>
    </div>
  );
}
