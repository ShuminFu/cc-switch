import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Route } from "lucide-react";
import { Checkbox } from "@/components/ui/checkbox";
import { Switch } from "@/components/ui/switch";
import { toast } from "@/lib/toast";
import type { Provider } from "@/types";
import {
  additiveProtocol,
  passthroughApi,
  passthroughKey,
  type PassthroughEntry,
} from "@/lib/api/passthrough";

interface PassthroughPanelProps {
  appId: string;
  providers: Provider[];
}

/**
 * RT-01 / RT-02: per-provider routing through the local proxy for additive
 * apps. A routed provider's base URL points at the proxy while it runs; its
 * fallbacks (same protocol) take over when it fails.
 */
export function PassthroughPanel({ appId, providers }: PassthroughPanelProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settings } = useQuery({
    queryKey: passthroughKey(appId),
    queryFn: () => passthroughApi.get(appId),
  });

  const save = async (providerId: string, entry: PassthroughEntry) => {
    try {
      const next = await passthroughApi.setProvider(appId, providerId, entry);
      queryClient.setQueryData(passthroughKey(appId), next);
      await queryClient.invalidateQueries({ queryKey: ["proxyStatus"] });
    } catch (e) {
      toast.error(t("passthrough.saveFailed"), { description: String(e) });
    }
  };

  const routedCount = providers.filter(
    (p) => settings?.providers[p.id]?.takeover,
  ).length;

  return (
    <details
      className="rounded-lg border border-border-default px-3 py-2 text-sm"
      data-testid="passthrough-panel"
    >
      <summary className="flex cursor-pointer items-center gap-2 font-medium">
        <Route className="h-4 w-4" aria-hidden="true" />
        {t("passthrough.title")}
        <span className="text-xs font-normal text-muted-foreground">
          {t("passthrough.routedCount", { count: routedCount })}
        </span>
      </summary>
      <p className="mt-2 text-xs text-muted-foreground">
        {t("passthrough.description")}
      </p>
      <ul className="mt-2 divide-y divide-border-default">
        {providers.map((provider) => {
          const entry: PassthroughEntry = settings?.providers[provider.id] ?? {
            takeover: false,
            fallbacks: [],
          };
          const protocol = additiveProtocol(appId, provider.settingsConfig);
          const candidates = providers.filter(
            (p) =>
              p.id !== provider.id &&
              additiveProtocol(appId, p.settingsConfig) === protocol,
          );
          return (
            <li key={provider.id} className="space-y-1 py-2">
              <div className="flex items-center justify-between gap-2">
                <span className="truncate">
                  {provider.name}
                  <span className="ml-2 text-[11px] text-muted-foreground">
                    {t(`passthrough.protocol.${protocol}`)}
                  </span>
                </span>
                <Switch
                  checked={entry.takeover}
                  aria-label={t("passthrough.route", { name: provider.name })}
                  onCheckedChange={(takeover) =>
                    void save(provider.id, { ...entry, takeover })
                  }
                />
              </div>
              {candidates.length > 0 && (
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
                  <span>{t("passthrough.fallbacks")}</span>
                  {candidates.map((c) => (
                    <label key={c.id} className="flex items-center gap-1">
                      <Checkbox
                        checked={entry.fallbacks.includes(c.id)}
                        onCheckedChange={(on) =>
                          void save(provider.id, {
                            ...entry,
                            fallbacks:
                              on === true
                                ? [...entry.fallbacks, c.id]
                                : entry.fallbacks.filter((id) => id !== c.id),
                          })
                        }
                      />
                      {c.name}
                    </label>
                  ))}
                </div>
              )}
            </li>
          );
        })}
      </ul>
    </details>
  );
}
